//! A mirror's own HTTP/1.1 connections to its shadow endpoints.
//!
//! A copy sent through the shadow cluster's ordinary client costs a
//! connection whenever it times out: HTTP/1.1 cannot cancel one request
//! and keep the connection, so the client closes it, and the next copy
//! opens another. A shadow slower than the mirror's timeout then costs a
//! TCP connect and close for every copy, on the threads that serve the
//! primaries ([docs/benchmarks/mirroring.md]).
//!
//! [`ShadowConns`] keeps the copies off that path:
//!
//! - **Bounded.** At most `max_per_endpoint` connections to each endpoint,
//!   idle or busy, connecting included. A copy that finds them all busy is
//!   refused at once by [`ShadowConns::lease`], before anything is built or
//!   sent, so a shadow that cannot keep up is sent what it can take and
//!   the rest costs a lock and a counter.
//! - **Kept.** A copy that ran out of time keeps its connection while the
//!   mirror lingers ([`crate::mirror::MirrorTarget::linger`]); when the
//!   late answer arrives and its body is read to the end, the connection
//!   goes back to the idle list for the next copy, instead of being
//!   closed. Only a copy whose answer is later still, or broken, closes
//!   its connection.
//! - **Its own.** The connections are not the cluster's, so copies never
//!   take a pooled connection a primary would have reused, and the
//!   cluster's pool never hands a primary a connection a copy left in a
//!   bad state.
//!
//! The pool speaks cleartext or TLS as the shadow cluster does.
//!
//! The copies themselves run on [`copies`]: one thread of the process's
//! own, with a runtime that drives every mirror's copies, their
//! connections and their late answers. A primary's worker only takes a
//! lease, builds the copy and hands it over, so a copy's writes, reads
//! and wake-ups never sit in a worker's queue ahead of a primary's
//! ([docs/benchmarks/mirroring.md]).
//!
//! [docs/benchmarks/mirroring.md]: https://github.com/laiwf94/edgefront/blob/main/docs/benchmarks/mirroring.md

use std::collections::HashMap;
use std::fmt;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use bytes::Bytes;
use edgefront_core::body::{Body, BoxError};
use edgefront_core::http1::{ClientError, MIN_BUFFER, TlsTo};
use http::{Request, Response, Uri};
use hyper::body::{Body as HttpBody, Frame, Incoming, SizeHint};
use hyper::client::conn::http1 as conn_http1;
use hyper_util::rt::TokioIo;
use rustls::pki_types::ServerName;
use tokio::net::TcpStream;
use tokio::runtime::Handle;

/// How long a copy that ran out of time keeps its HTTP/1.1 connection
/// waiting for the late answer before the connection is closed.
pub const LINGER: Duration = Duration::from_secs(5);

/// How long an idle connection is kept, as the cluster's client keeps
/// its own.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(90);

type Sender = conn_http1::SendRequest<Body>;

/// The name of the thread [`copies`] runs on.
pub const COPIES_THREAD: &str = "edgefront-mirror";

/// The runtime every mirror's copies to an HTTP/1.1 shadow run on: a
/// single-threaded runtime on a thread of its own ([`COPIES_THREAD`]),
/// started on first use and kept for the life of the process. `None`
/// when it cannot be started, and the copies then run beside the
/// primaries as before.
///
/// One thread is enough for what it carries: a copy is a write, a read
/// and a few task polls, about 10 µs of CPU, and every mirror holds its
/// copies to `max_in_flight` and its connections to `max_connections`,
/// so a thread that falls behind refuses copies rather than queueing
/// them.
pub fn copies() -> Option<Handle> {
    static COPIES: OnceLock<Option<Handle>> = OnceLock::new();
    COPIES.get_or_init(start_copies).clone()
}

fn start_copies() -> Option<Handle> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| tracing::warn!(error = %e, "cannot start the mirror's runtime"))
        .ok()?;
    let handle = rt.handle().clone();
    std::thread::Builder::new()
        .name(COPIES_THREAD.into())
        .spawn(move || rt.block_on(std::future::pending::<()>()))
        .map_err(|e| tracing::warn!(error = %e, "cannot start the mirror's thread"))
        .ok()?;
    Some(handle)
}

/// Connections to one endpoint.
#[derive(Default)]
struct Slots {
    /// Connections counted against the limit: idle, busy or connecting.
    open: usize,
    /// Idle connections and when each went idle, the latest last.
    idle: Vec<(Sender, Instant)>,
}

/// What [`ShadowConns`] has done, counted since it was made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShadowCounts {
    /// Connections opened.
    pub opened: u64,
    /// Copies sent on a connection an earlier copy used.
    pub reused: u64,
    /// Copies refused because every connection to the endpoint was busy.
    pub refused: u64,
}

/// A mirror's HTTP/1.1 connections to the endpoints of its shadow
/// cluster, at most `max_per_endpoint` to each.
pub struct ShadowConns {
    max_per_endpoint: usize,
    connect_timeout: Duration,
    max_buf: usize,
    tls: Option<TlsTo>,
    endpoints: Mutex<HashMap<Arc<str>, Slots>>,
    opened: AtomicU64,
    reused: AtomicU64,
    refused: AtomicU64,
}

impl fmt::Debug for ShadowConns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShadowConns")
            .field("max_per_endpoint", &self.max_per_endpoint)
            .field("tls", &self.tls.is_some())
            .field("counts", &self.counts())
            .finish_non_exhaustive()
    }
}

impl ShadowConns {
    /// At most `max_per_endpoint` (at least one) connections to each
    /// endpoint, each connect given `connect_timeout`, over TLS when
    /// `tls` is set, reading response heads of up to `max_header_bytes`.
    pub fn new(
        max_per_endpoint: usize,
        connect_timeout: Duration,
        max_header_bytes: usize,
        tls: Option<TlsTo>,
    ) -> ShadowConns {
        ShadowConns {
            max_per_endpoint: max_per_endpoint.max(1),
            connect_timeout,
            max_buf: max_header_bytes.max(MIN_BUFFER),
            tls,
            endpoints: Mutex::new(HashMap::new()),
            opened: AtomicU64::new(0),
            reused: AtomicU64::new(0),
            refused: AtomicU64::new(0),
        }
    }

    /// The most connections to one endpoint.
    pub fn max_per_endpoint(&self) -> usize {
        self.max_per_endpoint
    }

    /// Whether the connections speak TLS.
    pub fn tls(&self) -> bool {
        self.tls.is_some()
    }

    /// The counts now.
    pub fn counts(&self) -> ShadowCounts {
        ShadowCounts {
            opened: self.opened.load(Ordering::Relaxed),
            reused: self.reused.load(Ordering::Relaxed),
            refused: self.refused.load(Ordering::Relaxed),
        }
    }

    /// The connections to `endpoint` counted against the limit now, and
    /// how many of them are idle.
    pub fn open(&self, endpoint: &str) -> (usize, usize) {
        let map = self.endpoints.lock().unwrap_or_else(|p| p.into_inner());
        map.get(endpoint).map_or((0, 0), |s| (s.open, s.idle.len()))
    }

    /// A connection to `endpoint` (`host:port`) for one copy: an idle one,
    /// or the right to open one while fewer than the limit are open.
    /// `None` when every connection to it is busy. Never waits.
    pub fn lease(self: &Arc<Self>, endpoint: &Arc<str>) -> Option<Lease> {
        let mut map = self.endpoints.lock().unwrap_or_else(|p| p.into_inner());
        let slots = map.entry(Arc::clone(endpoint)).or_default();
        while let Some((sender, since)) = slots.idle.pop() {
            if sender.is_closed() || since.elapsed() >= IDLE_TIMEOUT {
                slots.open -= 1;
                continue;
            }
            return Some(Lease {
                conns: Arc::clone(self),
                endpoint: Arc::clone(endpoint),
                sender: Some(sender),
                kept: false,
            });
        }
        if slots.open >= self.max_per_endpoint {
            drop(map);
            self.refused.fetch_add(1, Ordering::Relaxed);
            return None;
        }
        slots.open += 1;
        Some(Lease {
            conns: Arc::clone(self),
            endpoint: Arc::clone(endpoint),
            sender: None,
            kept: false,
        })
    }

    /// Puts a connection whose last answer was read to its end back on
    /// the idle list. The connection keeps its place under the limit.
    fn give_back(&self, endpoint: &Arc<str>, sender: Sender) {
        let mut map = self.endpoints.lock().unwrap_or_else(|p| p.into_inner());
        let Some(slots) = map.get_mut(endpoint) else {
            return;
        };
        if sender.is_closed() {
            slots.open -= 1;
        } else {
            slots.idle.push((sender, Instant::now()));
        }
    }

    /// Takes a closed or failed connection's place off the limit.
    fn release(&self, endpoint: &Arc<str>) {
        let mut map = self.endpoints.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(slots) = map.get_mut(endpoint) {
            slots.open -= 1;
        }
    }

    async fn connect(&self, endpoint: &str) -> Result<Sender, ClientError> {
        let tcp = tokio::time::timeout(self.connect_timeout, TcpStream::connect(endpoint))
            .await
            .map_err(|_| ClientError::ConnectTimeout)?
            .map_err(|_| ClientError::Connect)?;
        let _ = tcp.set_nodelay(true);
        self.opened.fetch_add(1, Ordering::Relaxed);
        let mut builder = conn_http1::Builder::new();
        builder.max_buf_size(self.max_buf);
        let Some(tls) = &self.tls else {
            let (sender, conn) = builder
                .handshake(TokioIo::new(tcp))
                .await
                .map_err(|_| ClientError::Connect)?;
            tokio::spawn(async move {
                let _ = conn.await;
            });
            return Ok(sender);
        };
        let name = match tls.server_name() {
            Some(n) => n.clone(),
            None => {
                let host = endpoint
                    .rsplit_once(':')
                    .map_or(endpoint, |(h, _)| h)
                    .trim_matches(['[', ']']);
                ServerName::try_from(host.to_owned()).map_err(|_| ClientError::Connect)?
            }
        };
        let connector = tokio_rustls::TlsConnector::from(tls.client_config());
        let stream = tokio::time::timeout(self.connect_timeout, connector.connect(name, tcp))
            .await
            .map_err(|_| ClientError::ConnectTimeout)?
            .map_err(|e| {
                tracing::debug!(endpoint, error = %e, "tls to the shadow failed");
                ClientError::Connect
            })?;
        let (sender, conn) = builder
            .handshake(TokioIo::new(stream))
            .await
            .map_err(|_| ClientError::Connect)?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        Ok(sender)
    }
}

/// One copy's place among the connections to an endpoint: an idle
/// connection, or the right to open one. Dropped before its answer has
/// been read to the end, it closes the connection and frees the place.
pub struct Lease {
    conns: Arc<ShadowConns>,
    endpoint: Arc<str>,
    sender: Option<Sender>,
    /// Set once the connection, and its place, went back to the idle
    /// list.
    kept: bool,
}

impl fmt::Debug for Lease {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lease")
            .field("endpoint", &self.endpoint)
            .field("idle", &self.sender.is_some())
            .finish()
    }
}

impl Lease {
    /// The endpoint this lease is for.
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Sends `req` on the leased connection, opening it first when the
    /// lease holds none or its idle connection has since closed. The URI
    /// is sent in origin form; the caller sets `Host` and the framing.
    /// The answer's body gives the connection back once read to its end.
    pub async fn send(
        mut self,
        mut req: Request<Body>,
    ) -> Result<Response<LeasedBody>, ClientError> {
        let origin_form = req
            .uri()
            .path_and_query()
            .map_or_else(|| Uri::from_static("/"), |p| Uri::from(p.clone()));
        *req.uri_mut() = origin_form;
        let idle = match self.sender.take() {
            Some(mut s) => s.ready().await.is_ok().then_some(s),
            None => None,
        };
        let mut sender = match idle {
            Some(s) => {
                self.conns.reused.fetch_add(1, Ordering::Relaxed);
                s
            }
            None => self.conns.connect(&self.endpoint).await?,
        };
        let resp = match sender.send_request(req).await {
            Ok(resp) => resp,
            Err(e) if e.is_parse_too_large() => return Err(ClientError::HeadersTooLarge),
            Err(_) => return Err(ClientError::Protocol),
        };
        self.sender = Some(sender);
        let (parts, body) = resp.into_parts();
        let ended = body.is_end_stream();
        let mut body = LeasedBody {
            body,
            lease: Some(self),
        };
        if ended {
            body.done();
        }
        Ok(Response::from_parts(parts, body))
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        // The connection, if any, closes with its sender: it is mid-way
        // through an exchange or was never opened.
        self.sender = None;
        self.conns.release(&self.endpoint);
    }
}

/// A shadow's answer, giving its connection back when read to the end.
pub struct LeasedBody {
    body: Incoming,
    lease: Option<Lease>,
}

impl LeasedBody {
    fn done(&mut self) {
        if let Some(mut lease) = self.lease.take()
            && let Some(sender) = lease.sender.take()
        {
            // The place goes with the connection to the idle list.
            lease.kept = true;
            lease.conns.give_back(&lease.endpoint, sender);
        }
    }
}

impl HttpBody for LeasedBody {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        let this = &mut *self;
        let polled = Pin::new(&mut this.body).poll_frame(cx);
        match &polled {
            Poll::Ready(None) => this.done(),
            Poll::Ready(Some(Ok(_))) if this.body.is_end_stream() => this.done(),
            // A broken body drops the lease with its connection.
            Poll::Ready(Some(Err(_))) => this.lease = None,
            _ => {}
        }
        polled.map(|f| f.map(|r| r.map_err(BoxError::from)))
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The thread a task spawned on `rt` runs on.
    fn ran_on(rt: &Handle) -> (Option<String>, std::thread::ThreadId) {
        let (tx, rx) = std::sync::mpsc::channel();
        rt.spawn(async move {
            let me = std::thread::current();
            let _ = tx.send((me.name().map(str::to_owned), me.id()));
        });
        rx.recv_timeout(Duration::from_secs(5))
            .expect("the copies' runtime runs its tasks")
    }

    #[test]
    fn copies_run_on_one_thread_of_their_own() {
        let rt = copies().expect("the copies' runtime starts");
        let (name, id) = ran_on(&rt);
        assert_eq!(name.as_deref(), Some(COPIES_THREAD));
        assert_ne!(id, std::thread::current().id());
        // Every call hands out the same runtime, on the same thread.
        let again = copies().expect("the copies' runtime is kept");
        assert_eq!(ran_on(&again).1, id);
        // It has timers and I/O, for deadlines and connections.
        let (tx, rx) = std::sync::mpsc::channel();
        rt.spawn(async move {
            tokio::time::sleep(Duration::from_millis(1)).await;
            let bound = tokio::net::TcpListener::bind("127.0.0.1:0").await.is_ok();
            let _ = tx.send(bound);
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(true));
    }
}
