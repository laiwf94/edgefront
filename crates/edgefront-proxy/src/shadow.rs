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
//!   the rest costs a lookup and a counter. The lease on a worker takes
//!   no lock but the map's shared read lock: it counts the copy against
//!   the endpoint's limit with one atomic step, and the copy takes an
//!   idle connection, or opens one, when its task sends it.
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
//! - **Spoken by the copy.** A copy writes its request and reads its
//!   answer in its own task ([`wire`]): the head and the body that is
//!   ready in one write, the answer parsed from the connection's buffer,
//!   with no connection task, channel or wake-up between them.
//!
//! - **Pipelined, when gathered.** Copies to one endpoint whose bodies
//!   are all here can go together ([`Copies`], [`Lease::pipeline`]):
//!   several requests in one write, their answers read back in order, so
//!   they share the write, the read and the wake-ups on both sides that
//!   a copy alone pays for. On the request path the mirror gathers
//!   copies with no body into each endpoint's open batch
//!   ([`ShadowConns::gather`]), which goes on one lease when it is full
//!   or its window ends.
//!
//! The pool speaks cleartext or TLS as the shadow cluster does.
//!
//! [docs/benchmarks/mirroring.md]: https://github.com/laiwf94/edgefront/blob/main/docs/benchmarks/mirroring.md

use std::collections::HashMap;
use std::fmt;
use std::hash::{BuildHasherDefault, Hasher};
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use bytes::Bytes;
use edgefront_core::body::{Body, BoxError};
use edgefront_core::http1::{ClientError, MIN_BUFFER, TlsTo};
use http::{Method, Request, Response};
use hyper::body::{Body as HttpBody, Frame, SizeHint};
use rustls::pki_types::ServerName;
use tokio::net::TcpStream;

mod wire;

use wire::{Batch, Conn, Decoder, Failed, Framing, Io, Step};

use crate::endpoint::InFlight;
use crate::mirror::{CopyOf, Gather, Joined, MirrorFuture, MirrorTarget, Refused, Reserved};

/// How long a copy that ran out of time keeps its HTTP/1.1 connection
/// waiting for the late answer before the connection is closed.
pub const LINGER: Duration = Duration::from_secs(5);

/// How long an idle connection is kept, as the cluster's client keeps
/// its own.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(90);

/// The hasher of [`ShadowConns`]'s map: 64-bit FNV-1a over the address.
/// Every lease looks its endpoint up on a worker, under the map's lock;
/// std's SipHash took about a tenth of a lease there (#98). The addresses
/// come from the configuration and discovery, not from clients, so the
/// map needs no defence against chosen collisions.
type ByAddress = BuildHasherDefault<Fnv1a>;

/// 64-bit FNV-1a.
struct Fnv1a(u64);

impl Default for Fnv1a {
    fn default() -> Fnv1a {
        Fnv1a(0xcbf2_9ce4_8422_2325)
    }
}

impl Hasher for Fnv1a {
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

/// Connections to one endpoint.
///
/// A lease counts in `busy` from the moment a worker takes it until its
/// connection goes back to `idle` or closes. Every connection is either
/// held by a lease or idle, and a lease opens one only when it finds
/// `idle` empty, so the endpoint never has more connections than leases
/// in `busy`, which never exceeds the limit. A lease is refused exactly
/// when `busy` is at the limit: with fewer busy, an idle connection is
/// waiting or there is room to open one.
struct Slots {
    /// The endpoint, `host:port`.
    address: Arc<str>,
    /// How to open a connection, and the counts; held here so a lease
    /// holds these slots alone.
    dialer: Arc<Dialer>,
    /// Leases held: on a connection, opening one or about to take an idle
    /// one. Taken on the workers without a lock.
    busy: AtomicUsize,
    /// Idle connections and when each stops being kept, [`IDLE_TIMEOUT`]
    /// after it went idle, the latest last: the copy that takes one
    /// compares the time with the clock, and works out no duration. Only
    /// a copy's task takes one, when it sends, and gives it back, when
    /// its answer ends; the lease itself never touches the list.
    idle: Mutex<Vec<(Conn, Instant)>>,
    /// The copies being gathered to go to the endpoint together, when
    /// the mirror gathers them ([`ShadowConns::gather`]).
    gathering: Mutex<Gathering>,
}

/// An endpoint's open batch, and the room a sent one leaves for the next.
#[derive(Default)]
struct Gathering {
    open: Option<Open>,
    /// Tells batches apart, so a window that ends after its batch went
    /// full does not take the next one.
    next: u64,
    /// A sent batch's buffers, cleared, for the next to fill.
    spare: Option<(Batch, Vec<Member>)>,
}

/// A batch taking copies: its lease is held by the task that sends it.
struct Open {
    id: u64,
    batch: Batch,
    members: Vec<Member>,
    /// Hands the batch to its task as soon as it is full.
    full: tokio::sync::oneshot::Sender<(Batch, Vec<Member>)>,
}

/// A gathered copy's accounting, and what else it holds until its batch
/// ends (its endpoint's in-flight count, on the request path).
struct Member {
    joined: Joined,
    _held: Option<InFlight>,
}

/// How a mirror gathers its copies to each endpoint ([`ShadowConns::gather`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Batching {
    /// The most copies in a batch: it goes as soon as it holds this many.
    /// At least 2; 1 would gather nothing.
    pub max_batch: usize,
    /// How long a batch waits for more copies after its first.
    pub window: Duration,
}

impl Slots {
    fn idle(&self) -> std::sync::MutexGuard<'_, Vec<(Conn, Instant)>> {
        self.idle.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn gathering(&self) -> std::sync::MutexGuard<'_, Gathering> {
        self.gathering.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The latest idle connection still open and not idle too long,
    /// closing those that are. A connection the shadow closed while it
    /// was idle is found here only if the runtime has seen it readable;
    /// otherwise the copy finds out when it sends, and goes again.
    fn take_idle(&self) -> Option<Conn> {
        loop {
            let (mut conn, expires) = self.idle().pop()?;
            if Instant::now() < expires && conn.is_open() {
                return Some(conn);
            }
        }
    }

    /// Ends a lease: its place goes back to the limit.
    fn end(&self) {
        self.busy.fetch_sub(1, Ordering::Release);
    }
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
    /// Batches of gathered copies sent, each on one lease.
    pub batches: u64,
}

/// A mirror's HTTP/1.1 connections to the endpoints of its shadow
/// cluster, at most `max_per_endpoint` to each.
pub struct ShadowConns {
    max_per_endpoint: usize,
    batching: Option<Batching>,
    dialer: Arc<Dialer>,
    endpoints: RwLock<HashMap<Arc<str>, Arc<Slots>, ByAddress>>,
}

/// How a mirror's connections are opened, and what they have done.
struct Dialer {
    connect_timeout: Duration,
    max_buf: usize,
    tls: Option<TlsTo>,
    opened: AtomicU64,
    reused: AtomicU64,
    refused: AtomicU64,
    batches: AtomicU64,
}

impl fmt::Debug for ShadowConns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShadowConns")
            .field("max_per_endpoint", &self.max_per_endpoint)
            .field("tls", &self.tls())
            .field("batching", &self.batching)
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
            batching: None,
            dialer: Arc::new(Dialer {
                connect_timeout,
                max_buf: max_header_bytes.max(MIN_BUFFER),
                tls,
                opened: AtomicU64::new(0),
                reused: AtomicU64::new(0),
                refused: AtomicU64::new(0),
                batches: AtomicU64::new(0),
            }),
            endpoints: RwLock::new(HashMap::default()),
        }
    }

    /// The same connections gathering copies as `batching` says
    /// ([`ShadowConns::gather`]), or sending each alone when it holds
    /// fewer than two copies a batch.
    pub fn with_batching(mut self, batching: Option<Batching>) -> ShadowConns {
        self.batching = batching.filter(|b| b.max_batch > 1);
        self
    }

    /// How copies are gathered, when they are.
    pub fn batching(&self) -> Option<Batching> {
        self.batching
    }

    /// The most connections to one endpoint.
    pub fn max_per_endpoint(&self) -> usize {
        self.max_per_endpoint
    }

    /// Whether the connections speak TLS.
    pub fn tls(&self) -> bool {
        self.dialer.tls.is_some()
    }

    /// The counts now.
    pub fn counts(&self) -> ShadowCounts {
        ShadowCounts {
            opened: self.dialer.opened.load(Ordering::Relaxed),
            reused: self.dialer.reused.load(Ordering::Relaxed),
            refused: self.dialer.refused.load(Ordering::Relaxed),
            batches: self.dialer.batches.load(Ordering::Relaxed),
        }
    }

    /// The connections to `endpoint` counted against the limit now, and
    /// how many of them are idle.
    pub fn open(&self, endpoint: &str) -> (usize, usize) {
        let map = self.endpoints.read().unwrap_or_else(|p| p.into_inner());
        map.get(endpoint).map_or((0, 0), |s| {
            let idle = s.idle().len();
            (s.busy.load(Ordering::Acquire) + idle, idle)
        })
    }

    /// `endpoint`'s slots, made on its first lease. Only that lease takes
    /// a reference to the address, for the map; later ones share the map
    /// with the other workers under its read lock.
    fn slots(&self, endpoint: &Arc<str>) -> Arc<Slots> {
        let map = self.endpoints.read().unwrap_or_else(|p| p.into_inner());
        if let Some(slots) = map.get(endpoint) {
            return Arc::clone(slots);
        }
        drop(map);
        let mut map = self.endpoints.write().unwrap_or_else(|p| p.into_inner());
        let slots = map
            .entry(Arc::clone(endpoint))
            .or_insert_with_key(|address| {
                Arc::new(Slots {
                    address: Arc::clone(address),
                    dialer: Arc::clone(&self.dialer),
                    busy: AtomicUsize::new(0),
                    idle: Mutex::new(Vec::new()),
                    gathering: Mutex::new(Gathering::default()),
                })
            });
        Arc::clone(slots)
    }

    /// A place among the connections to `endpoint` (`host:port`) for one
    /// copy: the copy takes an idle connection when it is sent, or opens
    /// one. `None` when every connection to it is busy. Never waits, and
    /// takes no lock but the map's read lock: an atomic step counts the
    /// lease, and the idle list and its clock are left to the copy.
    pub fn lease(&self, endpoint: &Arc<str>) -> Option<Lease> {
        self.lease_on(self.slots(endpoint))
    }

    fn lease_on(&self, slots: Arc<Slots>) -> Option<Lease> {
        let max = self.max_per_endpoint;
        // A compare-and-swap loop, written out: `fetch_update` is
        // deprecated on newer toolchains and `try_update` is past the
        // workspace's rust-version.
        let mut busy = slots.busy.load(Ordering::Relaxed);
        loop {
            if busy >= max {
                self.dialer.refused.fetch_add(1, Ordering::Relaxed);
                return None;
            }
            match slots.busy.compare_exchange_weak(
                busy,
                busy + 1,
                Ordering::Acquire,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(now) => busy = now,
            }
        }
        Some(Lease {
            slots,
            conn: None,
            kept: false,
        })
    }
}

impl ShadowConns {
    /// Gathers a copy with no body to `endpoint` into its open batch, or
    /// opens one on a lease of its own, as [`ShadowConns::batching`] says.
    /// The batch goes on that lease, its copies pipelined in one write
    /// ([`Lease::pipeline`]), once it holds `max_batch` copies or
    /// `window` after it opened, whichever comes first, from a task of
    /// its own, held to its first copy's deadline and lingering as the
    /// mirror does. Each copy's `joined` is told how it went, and `held`
    /// is kept until the batch ends.
    ///
    /// [`Gather::Refused`] when a batch is to open and every connection
    /// to the endpoint is busy; [`Gather::Alone`] when copies are not
    /// gathered or this one cannot be encoded (a CONNECT, or a transfer
    /// coding other than chunked). Never waits: a copy takes the
    /// endpoint's lock long enough to encode its head. Must be called
    /// inside a tokio runtime.
    pub(crate) fn gather(
        &self,
        endpoint: &Arc<str>,
        copy: &CopyOf<'_>,
        joined: Joined,
        held: Option<InFlight>,
    ) -> Result<(), Gather> {
        let Some(batching) = self.batching else {
            return Err(Gather::Alone(joined));
        };
        let slots = self.slots(endpoint);
        let mut g = slots.gathering();
        let member = Member {
            joined,
            _held: held,
        };
        if let Some(open) = g.open.as_mut() {
            if open
                .batch
                .push_empty(copy.method, copy.uri, copy.headers, copy.shadow_host_suffix)
                .is_err()
            {
                return Err(Gather::Alone(member.joined));
            }
            open.members.push(member);
            if open.members.len() >= batching.max_batch
                && let Some(open) = g.open.take()
            {
                drop(g);
                // The task may have ended at its window at this moment;
                // then it took the batch from `open` first, and this is
                // not reached.
                let _ = open.full.send((open.batch, open.members));
            }
            return Ok(());
        }
        let (mut batch, mut members) = g.spare.take().unwrap_or_default();
        if batch
            .push_empty(copy.method, copy.uri, copy.headers, copy.shadow_host_suffix)
            .is_err()
        {
            g.spare = Some((batch, members));
            return Err(Gather::Alone(member.joined));
        }
        let Some(lease) = self.lease_on(Arc::clone(&slots)) else {
            batch.clear();
            g.spare = Some((batch, members));
            return Err(Gather::Refused);
        };
        let deadline = member.joined.deadline();
        let linger = member.joined.linger();
        members.push(member);
        let (full, filled) = tokio::sync::oneshot::channel();
        let id = g.next;
        g.next = g.next.wrapping_add(1);
        g.open = Some(Open {
            id,
            batch,
            members,
            full,
        });
        drop(g);
        let window = tokio::time::Instant::now() + batching.window;
        drop(tokio::spawn(send_batch(
            slots, lease, id, filled, window, deadline, linger,
        )));
        Ok(())
    }
}

/// A mirror's target of one endpoint over [`ShadowConns`]: each copy
/// goes alone on a lease, or gathered with others when the connections
/// gather ([`ShadowConns::with_batching`]). The request path's shadow
/// cluster picks the endpoint of each copy with its balancer instead;
/// this is for a shadow of one endpoint, and for measuring the copies.
pub struct ShadowTarget {
    conns: Arc<ShadowConns>,
    endpoint: Arc<str>,
}

impl ShadowTarget {
    /// Copies to `endpoint` (`host:port`) over `conns`.
    pub fn new(conns: Arc<ShadowConns>, endpoint: Arc<str>) -> ShadowTarget {
        ShadowTarget { conns, endpoint }
    }
}

impl fmt::Debug for ShadowTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShadowTarget")
            .field("endpoint", &self.endpoint)
            .field("conns", &self.conns)
            .finish()
    }
}

impl MirrorTarget for ShadowTarget {
    fn reserve(&self, _: &http::HeaderMap) -> Result<Reserved, Refused> {
        let lease = self.conns.lease(&self.endpoint).ok_or(Refused)?;
        Ok(Box::new(move |mut req: Request<Body>| {
            *req.version_mut() = http::Version::HTTP_11;
            Box::pin(async move {
                let resp = lease.send(req).await?;
                Ok(resp.map(http_body_util::BodyExt::boxed))
            }) as MirrorFuture
        }))
    }

    fn linger(&self) -> Duration {
        LINGER
    }

    fn gathers(&self) -> bool {
        self.conns.batching.is_some()
    }

    fn gather(&self, copy: &CopyOf<'_>, joined: Joined) -> Result<(), Gather> {
        self.conns.gather(&self.endpoint, copy, joined, None)
    }
}

/// Sends the batch `id` of `slots` on `lease` when it is full or its
/// `window` ends, and tells each copy how it went.
async fn send_batch(
    slots: Arc<Slots>,
    lease: Lease,
    id: u64,
    mut filled: tokio::sync::oneshot::Receiver<(Batch, Vec<Member>)>,
    window: tokio::time::Instant,
    deadline: tokio::time::Instant,
    linger: Duration,
) {
    let taken = tokio::select! {
        biased;
        full = &mut filled => full.ok(),
        () = tokio::time::sleep_until(window) => {
            let ours = {
                let mut g = slots.gathering();
                match g.open.take() {
                    Some(open) if open.id == id => Some((open.batch, open.members)),
                    other => {
                        g.open = other;
                        None
                    }
                }
            };
            match ours {
                Some(taken) => Some(taken),
                // Filled at the window's end: it is on its way.
                None => filled.await.ok(),
            }
        }
    };
    let Some((batch, mut members)) = taken else {
        return;
    };
    slots.dialer.batches.fetch_add(1, Ordering::Relaxed);
    {
        let mut run = std::pin::pin!(lease.pipeline_batch(&batch));
        match tokio::time::timeout_at(deadline, run.as_mut()).await {
            Ok(Ok(piped)) => {
                let answered = piped.answered.len();
                let lost = answered > 0 || piped.failed.is_none();
                for (i, m) in members.drain(..).enumerate() {
                    if i < answered {
                        m.joined.answered();
                    } else if lost {
                        m.joined.lost();
                    } else {
                        m.joined.failed();
                    }
                }
            }
            Ok(Err(e)) => {
                tracing::debug!(error = %e, "mirror batch failed");
                for m in members.drain(..) {
                    m.joined.failed();
                }
            }
            Err(_) => {
                // The copies no longer count under max_in_flight; the lease
                // bounds what the batch still holds.
                for m in &mut members {
                    m.joined.timed_out();
                }
                if !linger.is_zero() {
                    let _ = tokio::time::timeout(linger, run).await;
                }
                members.clear();
            }
        }
    }
    let mut batch = batch;
    batch.clear();
    let mut g = slots.gathering();
    if g.spare.is_none() {
        g.spare = Some((batch, members));
    }
}

impl Dialer {
    async fn connect(&self, endpoint: &str) -> Result<Conn, ClientError> {
        let tcp = tokio::time::timeout(self.connect_timeout, TcpStream::connect(endpoint))
            .await
            .map_err(|_| ClientError::ConnectTimeout)?
            .map_err(|_| ClientError::Connect)?;
        let _ = tcp.set_nodelay(true);
        self.opened.fetch_add(1, Ordering::Relaxed);
        let Some(tls) = &self.tls else {
            return Ok(Conn::new(Io::Tcp(tcp), self.max_buf));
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
        Ok(Conn::new(Io::Tls(Box::new(stream)), self.max_buf))
    }
}

/// One copy's place among the connections to an endpoint: an idle
/// connection, or the right to open one. Dropped before its answer has
/// been read to the end, it closes the connection and frees the place.
pub struct Lease {
    slots: Arc<Slots>,
    /// The connection, once the copy took or opened one.
    conn: Option<Conn>,
    /// Set once the connection, and its place, went back to the idle
    /// list.
    kept: bool,
}

impl fmt::Debug for Lease {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lease")
            .field("endpoint", &self.slots.address)
            .field("connected", &self.conn.is_some())
            .finish()
    }
}

impl Lease {
    /// The endpoint this lease is for.
    pub fn endpoint(&self) -> &str {
        &self.slots.address
    }

    /// Sends `req` on an idle connection to the endpoint, or on one it
    /// opens when none is idle. The request goes in origin form, with the
    /// `Content-Length` or `Transfer-Encoding` its headers give, or
    /// chunked when it has a body and neither; the caller sets `Host`. A
    /// request with no body that finds its idle connection closed by the
    /// shadow goes again on the next one, or a new one.
    ///
    /// The answer carries its status and version but not its header
    /// fields, which a copy never reads, and its body gives the
    /// connection back once read to the end. Errors are the
    /// [`ClientError`] of the exchange, or the request body's own error
    /// when that failed first.
    pub async fn send(mut self, req: Request<Body>) -> Result<Response<LeasedBody>, BoxError> {
        let (parts, mut body) = req.into_parts();
        if parts.method == Method::CONNECT {
            return Err(ClientError::Protocol.into());
        }
        let replayable = body.is_end_stream();
        let framing = Framing::of(&parts.headers, replayable)?;
        let dialer = &self.slots.dialer;
        loop {
            let (mut conn, reused) = match self.slots.take_idle() {
                Some(conn) => (conn, true),
                None => (dialer.connect(&self.slots.address).await?, false),
            };
            // Counted as it goes, as the copy is sent; a kept connection
            // found closed carried nothing, and is not counted.
            if reused {
                dialer.reused.fetch_add(1, Ordering::Relaxed);
            }
            let head = match conn.exchange(&parts, framing, &mut body).await {
                Ok(head) => head,
                Err(Failed::Stale) => {
                    if reused {
                        dialer.reused.fetch_sub(1, Ordering::Relaxed);
                        if replayable {
                            continue;
                        }
                    }
                    return Err(ClientError::Protocol.into());
                }
                Err(Failed::Wire(e)) => return Err(e.into()),
                Err(Failed::Body(e)) => return Err(e),
            };
            self.conn = Some(conn);
            let mut body = LeasedBody {
                lease: Some(self),
                decoder: head.decoder,
                keep_alive: head.keep_alive,
            };
            if body.decoder.ended() {
                body.finish();
            }
            let mut resp = Response::new(body);
            *resp.status_mut() = head.status;
            *resp.version_mut() = head.version;
            return Ok(resp);
        }
    }
}

/// Copies whose bodies are all here, gathered to go to one endpoint
/// pipelined in one write ([`Lease::pipeline`]). Kept and cleared between
/// batches, so gathering allocates nothing once it has grown.
#[derive(Debug, Default)]
pub struct Copies(Batch);

impl Copies {
    /// No copies yet.
    pub fn new() -> Copies {
        Copies::default()
    }

    /// Adds a copy: `req` in origin form with its body, all of it, framed
    /// by its `Content-Length` or `Transfer-Encoding`, or chunked when it
    /// has a body and neither; the caller sets `Host`. A CONNECT, or a
    /// request its headers cannot frame or whose body is not the length
    /// they give, is refused and the copies stay as they were.
    pub fn push(&mut self, req: &Request<Bytes>) -> Result<(), ClientError> {
        self.0
            .push(req.method(), req.uri(), req.headers(), req.body(), None)
    }

    /// How many copies are gathered.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether none are.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Empties the batch, keeping its room.
    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// How a pipelined batch of copies went ([`Lease::pipeline`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pipelined {
    /// The status of each copy answered, in the order they were gathered:
    /// the first `answered.len()` copies were answered, the rest not.
    pub answered: Vec<http::StatusCode>,
    /// Why the rest were not, when some were not.
    pub failed: Option<ClientError>,
}

impl Lease {
    /// Sends every copy in `copies` pipelined in one write on an idle
    /// connection to the endpoint, or on one it opens when none is idle,
    /// and reads their answers in order to the end of each body, which
    /// nobody reads. Pipelined copies share the write, the read and the
    /// wake-ups on both sides that one copy at a time pays for each
    /// (#98). The connection goes back to the idle list when every
    /// answer was read and the last lets it be kept; otherwise it closes.
    ///
    /// A batch that finds its idle connection closed by the shadow goes
    /// again on the next one, or a new one, as every body is here. An
    /// answer that is broken, or closes the connection, leaves the copies
    /// after it unanswered, as [`Pipelined`] tells; a shadow that does not
    /// take pipelined requests answers the first and closes. Errors are
    /// the connect's, or the exchange's when no answer arrived at all.
    pub async fn pipeline(self, copies: &Copies) -> Result<Pipelined, BoxError> {
        self.pipeline_batch(&copies.0).await
    }

    async fn pipeline_batch(mut self, batch: &Batch) -> Result<Pipelined, BoxError> {
        if batch.is_empty() {
            // Nothing to send: no connection is taken or opened, and the
            // place goes back with the lease.
            return Ok(Pipelined {
                answered: Vec::new(),
                failed: None,
            });
        }
        let dialer = &self.slots.dialer;
        let n = batch.len() as u64;
        loop {
            let (mut conn, reused) = match self.slots.take_idle() {
                Some(conn) => (conn, true),
                None => (dialer.connect(&self.slots.address).await?, false),
            };
            // Every copy after the first rides a connection an earlier
            // copy used; on a kept one, the first does too.
            let riding = if reused { n } else { n.saturating_sub(1) };
            dialer.reused.fetch_add(riding, Ordering::Relaxed);
            let piped = match conn.pipeline(batch).await {
                Ok(piped) => piped,
                // The connection was gone before any answer: every body
                // is here, so the batch goes again on a kept connection's
                // successor.
                Err(_) => {
                    dialer.reused.fetch_sub(riding, Ordering::Relaxed);
                    if reused {
                        continue;
                    }
                    return Err(ClientError::Protocol.into());
                }
            };
            if piped.keep_alive {
                self.kept = true;
                self.slots
                    .idle()
                    .push((conn, Instant::now() + IDLE_TIMEOUT));
                self.slots.end();
            }
            return Ok(Pipelined {
                answered: piped.answered,
                failed: piped.failed,
            });
        }
    }
}

impl Drop for Lease {
    fn drop(&mut self) {
        if self.kept {
            return;
        }
        // The connection, if any, closes with it: it is mid-way through
        // an exchange.
        self.conn = None;
        self.slots.end();
    }
}

/// A shadow's answer, giving its connection back when read to the end.
pub struct LeasedBody {
    /// The lease and its connection, until the body ends or breaks.
    lease: Option<Lease>,
    decoder: Decoder,
    keep_alive: bool,
}

impl LeasedBody {
    /// The body has been read to its end: the connection goes to the idle
    /// list, before the place is given back so a lease that finds room
    /// finds it there too, unless it cannot carry another copy.
    fn finish(&mut self) {
        self.decoder = Decoder::Done;
        let Some(mut lease) = self.lease.take() else {
            return;
        };
        let Some(conn) = lease.conn.take() else {
            return;
        };
        if self.keep_alive && conn.data().is_empty() {
            lease.kept = true;
            lease
                .slots
                .idle()
                .push((conn, Instant::now() + IDLE_TIMEOUT));
            lease.slots.end();
        }
    }

    /// The body broke: the connection closes with the lease.
    fn fail(&mut self) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        self.lease = None;
        self.decoder = Decoder::Done;
        Poll::Ready(Some(Err(ClientError::Protocol.into())))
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
        loop {
            let Some(conn) = this.lease.as_mut().and_then(|l| l.conn.as_mut()) else {
                return Poll::Ready(None);
            };
            let (used, step) = match this.decoder.decode(conn.data(), conn.max_trailers()) {
                Ok(decoded) => decoded,
                Err(()) => return this.fail(),
            };
            conn.consume(used);
            match step {
                Step::Data(data) => {
                    if this.decoder.ended() {
                        this.finish();
                    }
                    return Poll::Ready(Some(Ok(Frame::data(data))));
                }
                Step::Done => {
                    this.finish();
                    return Poll::Ready(None);
                }
                Step::More => match conn.poll_fill(cx) {
                    Poll::Pending => return Poll::Pending,
                    Poll::Ready(Ok(n)) if n > 0 => {}
                    // The close ends a body read to it, and breaks any
                    // other.
                    Poll::Ready(Ok(_)) if this.decoder == Decoder::Close => {
                        this.keep_alive = false;
                        this.finish();
                        return Poll::Ready(None);
                    }
                    Poll::Ready(_) => return this.fail(),
                },
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        self.decoder.ended()
    }

    fn size_hint(&self) -> SizeHint {
        match self.decoder {
            Decoder::Length(n) => SizeHint::with_exact(n),
            Decoder::Done => SizeHint::with_exact(0),
            _ => SizeHint::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_hash_is_fnv_1a() {
        // FNV-1a's published 64-bit values.
        let hash = |s: &[u8]| {
            let mut h = Fnv1a::default();
            h.write(s);
            h.finish()
        };
        assert_eq!(hash(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(hash(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn each_endpoint_keeps_its_own_limit() {
        // Two places to each of 300 endpoints, the map holding every
        // address once: the third lease of each is refused, and dropping
        // a lease that never sent frees its place.
        let conns = Arc::new(ShadowConns::new(2, Duration::from_secs(1), 0, None));
        let addrs: Vec<Arc<str>> = (0..300)
            .map(|i| Arc::from(format!("10.0.{}.{}:80", i / 250, i % 250 + 1)))
            .collect();
        let mut held = Vec::new();
        for a in &addrs {
            held.push(conns.lease(a).expect("a first place"));
            held.push(conns.lease(a).expect("a second place"));
            assert!(conns.lease(a).is_none(), "{a}: a third place");
        }
        // A lookup by an equal address that is another allocation finds
        // the same slots.
        let copy: Arc<str> = Arc::from(&*addrs[7]);
        assert!(conns.lease(&copy).is_none());
        for a in &addrs {
            assert_eq!(conns.open(a), (2, 0), "{a}");
            // Only the map's key and its slots share the address; a
            // lease takes no reference to it.
            assert_eq!(Arc::strong_count(a), 3, "{a}");
        }
        assert_eq!(conns.counts().refused, 301);
        drop(held);
        for a in &addrs {
            assert_eq!(conns.open(a), (0, 0), "{a}");
            assert_eq!(Arc::strong_count(a), 3, "{a}");
        }
    }

    /// A shadow on the loopback that answers every request on a
    /// connection with a two-byte body, counting connections accepted and
    /// the most open at once.
    async fn keep_alive_shadow() -> (Arc<str>, Arc<AtomicUsize>, Arc<AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a loopback port");
        let addr: Arc<str> = Arc::from(listener.local_addr().expect("bound").to_string());
        let (accepted, peak) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let live = Arc::new(AtomicUsize::new(0));
        let (a, p) = (Arc::clone(&accepted), Arc::clone(&peak));
        tokio::spawn(async move {
            while let Ok((mut tcp, _)) = listener.accept().await {
                a.fetch_add(1, Ordering::SeqCst);
                p.fetch_max(live.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                let live = Arc::clone(&live);
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 1024];
                    'conn: while let Ok(n) = tcp.read(&mut chunk).await {
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        while let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            buf.drain(..end + 4);
                            let ok = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok";
                            if tcp.write_all(ok).await.is_err() {
                                break 'conn;
                            }
                        }
                    }
                    live.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        (addr, accepted, peak)
    }

    #[test]
    fn connections_never_outnumber_the_limit_and_idle_ones_go_to_the_next_copy() {
        // Four threads lease and send 300 copies each to one endpoint with
        // room for two connections, as the workers lease and send the
        // copies: the shadow never sees a third connection, every
        // copy after the first two rides an idle one, and a lease dropped
        // before it sends leaves the idle connections where they were.
        use http_body_util::BodyExt;
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .expect("a runtime");
        rt.block_on(async {
            let (addr, accepted, peak) = keep_alive_shadow().await;
            let conns = Arc::new(ShadowConns::new(2, Duration::from_secs(1), 0, None));
            let sent = Arc::new(AtomicUsize::new(0));
            let tasks: Vec<_> = (0..4)
                .map(|_| {
                    let (conns, addr, sent) =
                        (Arc::clone(&conns), Arc::clone(&addr), Arc::clone(&sent));
                    tokio::spawn(async move {
                        let mut done = 0;
                        while done < 300 {
                            let Some(lease) = conns.lease(&addr) else {
                                tokio::task::yield_now().await;
                                continue;
                            };
                            let req = Request::builder()
                                .uri("/copy")
                                .header(http::header::HOST, "shadow")
                                .body(edgefront_core::body::empty())
                                .expect("a request");
                            let resp = lease.send(req).await.expect("the shadow answers");
                            let body = resp.into_body().collect().await.expect("a body");
                            assert_eq!(&body.to_bytes()[..], b"ok");
                            done += 1;
                            sent.fetch_add(1, Ordering::Relaxed);
                        }
                    })
                })
                .collect();
            for t in tasks {
                t.await.expect("every copy is sent");
            }
            let c = conns.counts();
            assert_eq!(sent.load(Ordering::Relaxed), 1200);
            assert!(c.opened <= 2, "{c:?}");
            assert_eq!(c.opened as usize, accepted.load(Ordering::SeqCst));
            assert!(peak.load(Ordering::SeqCst) <= 2);
            assert_eq!(c.opened + c.reused, 1200, "{c:?}");
            let (open, idle) = conns.open(&addr);
            assert_eq!((open, idle), (c.opened as usize, c.opened as usize));
            drop(conns.lease(&addr));
            assert_eq!(conns.open(&addr), (open, idle));
            // A lease that sends takes an idle connection rather than open
            // another.
            let lease = conns.lease(&addr).expect("room");
            let req = Request::builder()
                .uri("/again")
                .header(http::header::HOST, "shadow")
                .body(edgefront_core::body::empty())
                .expect("a request");
            let resp = lease.send(req).await.expect("the shadow answers");
            assert_eq!(conns.open(&addr), (open, idle - 1));
            resp.into_body().collect().await.expect("a body");
            assert_eq!(conns.open(&addr), (open, idle));
            assert_eq!(conns.counts().opened, c.opened);
        });
    }

    /// What a scripted shadow does with one request.
    #[derive(Clone, Copy)]
    struct Answer {
        bytes: &'static [u8],
        /// Written a byte at a time.
        split: bool,
        /// The connection closes after it.
        close: bool,
    }

    const fn answer(bytes: &'static [u8]) -> Answer {
        Answer {
            bytes,
            split: false,
            close: false,
        }
    }

    /// The end of the request at the front of `buf`, if it is all there:
    /// its head and the body its `content-length` or chunked framing says.
    fn request_end(buf: &[u8]) -> Option<usize> {
        let head = buf.windows(4).position(|w| w == b"\r\n\r\n")? + 4;
        let text = String::from_utf8_lossy(&buf[..head]).to_ascii_lowercase();
        if text.contains("transfer-encoding: chunked") {
            let mut at = head;
            loop {
                let (n, size) = wire::chunk_size(&buf[at..]).expect("a chunk size")?;
                at += n;
                if size == 0 {
                    // The trailer section, to its empty line.
                    loop {
                        let line = buf[at..].windows(2).position(|w| w == b"\r\n")?;
                        at += line + 2;
                        if line == 0 {
                            return Some(at);
                        }
                    }
                }
                at += usize::try_from(size).expect("a small chunk") + 2;
                if buf.len() < at {
                    return None;
                }
            }
        }
        let length = text
            .lines()
            .find_map(|l| l.strip_prefix("content-length:"))
            .map_or(0, |v| v.trim().parse::<usize>().expect("a length"));
        (buf.len() >= head + length).then_some(head + length)
    }

    /// The requests a scripted shadow received, as they arrived.
    type Seen = Mutex<Vec<Vec<u8>>>;

    /// A shadow on its own thread that answers the requests on each
    /// connection with the next of `answers`, recording each request as
    /// it arrived.
    fn scripted(answers: Vec<Answer>) -> (Arc<str>, Arc<Seen>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let addr: Arc<str> = Arc::from(listener.local_addr().expect("bound").to_string());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&seen);
        std::thread::spawn(move || {
            let mut answers = answers.into_iter();
            for tcp in listener.incoming() {
                let Ok(mut tcp) = tcp else { return };
                let _ = tcp.set_nodelay(true);
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    let Some(end) = request_end(&buf) else {
                        match tcp.read(&mut chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                        continue;
                    };
                    record.lock().unwrap().push(buf.drain(..end).collect());
                    let Some(a) = answers.next() else { return };
                    if a.split {
                        for b in a.bytes {
                            let _ = tcp.write_all(std::slice::from_ref(b));
                            let _ = tcp.flush();
                        }
                    } else {
                        let _ = tcp.write_all(a.bytes);
                    }
                    if a.close {
                        let _ = tcp.shutdown(std::net::Shutdown::Both);
                        break;
                    }
                }
            }
        });
        (addr, seen)
    }

    fn request(method: &str, uri: &str, body: Body) -> Request<Body> {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(http::header::HOST, "shadow")
            .body(body)
            .expect("a request")
    }

    /// Sends `req` on a lease of `conns` to `addr` and reads the answer:
    /// its status and body, or the error.
    async fn exchange(
        conns: &ShadowConns,
        addr: &Arc<str>,
        req: Request<Body>,
    ) -> Result<(u16, Bytes), BoxError> {
        use http_body_util::BodyExt;
        let lease = conns.lease(addr).expect("room");
        let resp = lease.send(req).await?;
        let status = resp.status().as_u16();
        let body = resp.into_body().collect().await?.to_bytes();
        Ok((status, body))
    }

    #[tokio::test]
    async fn answers_are_read_by_their_framing_on_one_kept_connection() {
        // Chunked with an extension and trailers, a byte at a time; an
        // interim answer before the final one; HEAD, 204 and 304 with no
        // body whatever they declare: all on the one connection.
        let (addr, seen) = scripted(vec![
            Answer {
                split: true,
                ..answer(b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n5;x=y\r\nhello\r\n6\r\n world\r\n0\r\nx-sum: 1\r\n\r\n")
            },
            answer(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 201 Created\r\ncontent-length: 3\r\n\r\nabc"),
            answer(b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\n"),
            answer(b"HTTP/1.1 204 No Content\r\n\r\n"),
            answer(b"HTTP/1.1 304 Not Modified\r\ncontent-length: 5\r\n\r\n"),
            answer(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: keep-alive\r\n\r\nok"),
        ]);
        let conns = ShadowConns::new(1, Duration::from_secs(1), 0, None);
        let empty = edgefront_core::body::empty;
        let want: [(&str, u16, &[u8]); 6] = [
            ("GET", 200, b"hello world"),
            ("GET", 201, b"abc"),
            ("HEAD", 200, b""),
            ("GET", 204, b""),
            ("GET", 304, b""),
            ("GET", 200, b"ok"),
        ];
        for (method, status, body) in want {
            let got = exchange(
                &conns,
                &addr,
                request(method, "http://ignored/p?q=1", empty()),
            )
            .await
            .expect("an answer");
            assert_eq!(got, (status, Bytes::from_static(body)), "{method} {status}");
            assert_eq!(conns.open(&addr), (1, 1), "{method} {status}: kept");
        }
        let c = conns.counts();
        assert_eq!((c.opened, c.reused), (1, 5));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 6);
        assert_eq!(&seen[0][..], b"GET /p?q=1 HTTP/1.1\r\nhost: shadow\r\n\r\n");
        assert!(seen[2].starts_with(b"HEAD /p?q=1 HTTP/1.1\r\n"));
    }

    #[tokio::test]
    async fn an_answer_that_cannot_be_followed_closes_its_connection() {
        // Connection: close; HTTP/1.0 without keep-alive; a body read to
        // the close; a body with bytes after its end. Each copy is
        // answered and none leaves a connection behind.
        let (addr, _) = scripted(vec![
            answer(b"HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: 2\r\n\r\nok"),
            answer(b"HTTP/1.0 200 OK\r\ncontent-length: 2\r\n\r\nok"),
            Answer {
                close: true,
                ..answer(b"HTTP/1.1 200 OK\r\n\r\nto the close")
            },
            Answer {
                close: true,
                ..answer(b"HTTP/1.1 200 OK\r\ntransfer-encoding: gzip\r\n\r\nraw")
            },
            answer(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nokHTTP/1.1"),
        ]);
        let conns = ShadowConns::new(4, Duration::from_secs(1), 0, None);
        let want: [&[u8]; 5] = [b"ok", b"ok", b"to the close", b"raw", b"ok"];
        for body in want {
            let got = exchange(
                &conns,
                &addr,
                request("GET", "/", edgefront_core::body::empty()),
            )
            .await
            .expect("an answer");
            assert_eq!(got, (200, Bytes::from_static(body)));
            assert_eq!(conns.open(&addr), (0, 0), "{body:?}: not kept");
        }
        assert_eq!(conns.counts().reused, 0);
    }

    #[tokio::test]
    async fn bad_answers_fail_the_copy_and_free_its_place() {
        let mut long = b"HTTP/1.1 200 OK\r\nx-long: ".to_vec();
        long.extend(std::iter::repeat_n(b'a', MIN_BUFFER));
        long.extend_from_slice(b"\r\n\r\n");
        let long: &'static [u8] = long.leak();
        let (addr, _) = scripted(vec![
            Answer {
                close: true,
                ..answer(long)
            },
            Answer {
                close: true,
                ..answer(b"HTTX/1.1 200 OK\r\n\r\n")
            },
            Answer {
                close: true,
                ..answer(b"HTTP/1.1 101 Switching Protocols\r\nupgrade: x\r\n\r\n")
            },
            Answer {
                close: true,
                ..answer(b"HTTP/1.1 200 OK\r\ncontent-length: 1\r\ncontent-length: 2\r\n\r\nok")
            },
            Answer {
                close: true,
                ..answer(b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\nshort")
            },
            Answer {
                close: true,
                ..answer(b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n5\r\nhelloXY")
            },
            Answer {
                close: true,
                ..answer(b"HTTP/1.1 2")
            },
        ]);
        let conns = ShadowConns::new(1, Duration::from_secs(1), 0, None);
        let want = [
            ClientError::HeadersTooLarge,
            ClientError::Protocol,
            ClientError::Protocol,
            ClientError::Protocol,
            ClientError::Protocol,
            ClientError::Protocol,
            ClientError::Protocol,
        ];
        for (i, want) in want.into_iter().enumerate() {
            let err = exchange(
                &conns,
                &addr,
                request("GET", "/", edgefront_core::body::empty()),
            )
            .await
            .expect_err("a broken answer");
            assert_eq!(
                err.downcast_ref::<ClientError>(),
                Some(&want),
                "answer {i}: {err}"
            );
            assert_eq!(conns.open(&addr), (0, 0), "answer {i}");
        }
        assert_eq!(conns.counts().opened, 7);
    }

    #[tokio::test]
    async fn a_body_goes_as_its_headers_frame_it() {
        use http_body_util::BodyExt;
        let ok = b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n";
        let (addr, seen) = scripted(vec![answer(ok), answer(ok), answer(ok), answer(ok)]);
        let conns = Arc::new(ShadowConns::new(1, Duration::from_secs(1), 0, None));

        // A sized body in one write with its head.
        let mut req = request("POST", "/sized", edgefront_core::body::full("hello"));
        req.headers_mut()
            .insert(http::header::CONTENT_LENGTH, http::HeaderValue::from(5));
        exchange(&conns, &addr, req).await.expect("an answer");

        // A streamed body with no length goes chunked, its trailers after
        // the last chunk; an empty frame writes no chunk.
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let req = request("PUT", "/streamed", Frames(rx).boxed());
        let sending = tokio::spawn({
            let (conns, addr) = (Arc::clone(&conns), Arc::clone(&addr));
            async move { exchange(&conns, &addr, req).await }
        });
        tx.send(Ok(Frame::data(Bytes::from_static(b"ab")))).unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        tx.send(Ok(Frame::data(Bytes::new()))).unwrap();
        tx.send(Ok(Frame::data(Bytes::from_static(b"0123456789abcdefg"))))
            .unwrap();
        let mut trailers = http::HeaderMap::new();
        trailers.insert("x-sum", http::HeaderValue::from_static("7"));
        tx.send(Ok(Frame::trailers(trailers))).unwrap();
        drop(tx);
        sending.await.expect("the copy's task").expect("an answer");

        // A body longer than its length, and a body that fails, end the
        // copy with no answer; the body's own error comes back.
        let mut req = request("POST", "/long", edgefront_core::body::full("toolong"));
        req.headers_mut()
            .insert(http::header::CONTENT_LENGTH, http::HeaderValue::from(3));
        let err = exchange(&conns, &addr, req).await.expect_err("too long");
        assert_eq!(
            err.downcast_ref::<ClientError>(),
            Some(&ClientError::Protocol)
        );
        #[derive(Debug)]
        struct Gone;
        impl fmt::Display for Gone {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("gone")
            }
        }
        impl std::error::Error for Gone {}
        let failing = Frames({
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
            tx.send(Ok(Frame::data(Bytes::from_static(b"x")))).unwrap();
            tx.send(Err(Box::new(Gone) as BoxError)).unwrap();
            rx
        });
        let err = exchange(&conns, &addr, request("POST", "/failing", failing.boxed()))
            .await
            .expect_err("the body failed");
        assert!(err.downcast_ref::<Gone>().is_some(), "{err}");
        assert_eq!(conns.open(&addr), (0, 0));

        let seen = seen.lock().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&seen[0]),
            "POST /sized HTTP/1.1\r\nhost: shadow\r\ncontent-length: 5\r\n\r\nhello"
        );
        assert_eq!(
            String::from_utf8_lossy(&seen[1]),
            "PUT /streamed HTTP/1.1\r\nhost: shadow\r\ntransfer-encoding: chunked\r\n\r\n\
             2\r\nab\r\n11\r\n0123456789abcdefg\r\n0\r\nx-sum: 7\r\n\r\n"
        );
    }

    /// A body of the frames sent on a channel, ending when it closes.
    struct Frames(tokio::sync::mpsc::UnboundedReceiver<Result<Frame<Bytes>, BoxError>>);

    impl HttpBody for Frames {
        type Data = Bytes;
        type Error = BoxError;

        fn poll_frame(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
            self.0.poll_recv(cx)
        }
    }

    #[tokio::test]
    async fn a_copy_without_a_body_goes_again_when_its_kept_connection_closed() {
        // The shadow closes each connection right after its answer; the
        // next copy finds its kept connection closed, before it sends or
        // when it reads, and goes on a new one.
        let close = Answer {
            close: true,
            ..answer(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
        };
        let (addr, seen) = scripted(vec![close; 20]);
        let conns = ShadowConns::new(1, Duration::from_secs(1), 0, None);
        for i in 0..20 {
            let got = exchange(
                &conns,
                &addr,
                request("GET", "/", edgefront_core::body::empty()),
            )
            .await
            .unwrap_or_else(|e| panic!("copy {i}: {e}"));
            assert_eq!(got, (200, Bytes::from_static(b"ok")));
        }
        assert_eq!(seen.lock().unwrap().len(), 20);
        assert_eq!(conns.counts().reused, 0);
        assert_eq!(conns.counts().opened, 20);
    }

    /// Gathers `reqs` and sends them pipelined on a lease of `conns` to
    /// `addr`.
    async fn pipeline(
        conns: &ShadowConns,
        addr: &Arc<str>,
        reqs: &[Request<Bytes>],
    ) -> Result<Pipelined, BoxError> {
        let mut copies = Copies::new();
        for r in reqs {
            copies.push(r).expect("a copy that can be framed");
        }
        assert_eq!(copies.len(), reqs.len());
        conns.lease(addr).expect("room").pipeline(&copies).await
    }

    fn ready(method: &str, uri: &str, body: &'static [u8]) -> Request<Bytes> {
        let mut req = Request::builder()
            .method(method)
            .uri(uri)
            .header(http::header::HOST, "shadow");
        if !body.is_empty() {
            req = req.header(http::header::CONTENT_LENGTH, body.len());
        }
        req.body(Bytes::from_static(body)).expect("a request")
    }

    #[tokio::test]
    async fn pipelined_copies_are_answered_in_order_on_one_kept_connection() {
        // Chunked a byte at a time, an interim answer, HEAD, 204 and 304
        // with no body whatever they declare, and a POST's answer: one
        // batch on one connection, then a second batch on the same one.
        let ok = answer(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok");
        let (addr, seen) = scripted(vec![
            Answer {
                split: true,
                ..answer(b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n5;x=y\r\nhello\r\n0\r\nx-sum: 1\r\n\r\n")
            },
            answer(b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 201 Created\r\ncontent-length: 3\r\n\r\nabc"),
            answer(b"HTTP/1.1 200 OK\r\ncontent-length: 10\r\n\r\n"),
            answer(b"HTTP/1.1 204 No Content\r\n\r\n"),
            answer(b"HTTP/1.1 304 Not Modified\r\ncontent-length: 5\r\n\r\n"),
            answer(b"HTTP/1.1 202 Accepted\r\ncontent-length: 0\r\n\r\n"),
            ok,
            ok,
            ok,
        ]);
        let conns = ShadowConns::new(1, Duration::from_secs(1), 0, None);
        let first = [
            ready("GET", "http://ignored/a?q=1", b""),
            ready("GET", "/b", b""),
            ready("HEAD", "/c", b""),
            ready("GET", "/d", b""),
            ready("GET", "/e", b""),
            ready("POST", "/f", b"body"),
        ];
        let got = pipeline(&conns, &addr, &first).await.expect("answers");
        let codes: Vec<u16> = got.answered.iter().map(|s| s.as_u16()).collect();
        assert_eq!(codes, [200, 201, 200, 204, 304, 202]);
        assert_eq!(got.failed, None);
        assert_eq!(conns.open(&addr), (1, 1), "kept");
        let again = [
            ready("GET", "/g", b""),
            ready("GET", "/h", b""),
            ready("GET", "/i", b""),
        ];
        let got = pipeline(&conns, &addr, &again).await.expect("answers");
        assert_eq!(got.answered.len(), 3);
        assert_eq!(got.failed, None);
        assert_eq!(conns.open(&addr), (1, 1), "kept again");
        // Nine copies on one connection: eight rode it after the first.
        let c = conns.counts();
        assert_eq!((c.opened, c.reused), (1, 8));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 9);
        assert_eq!(&seen[0][..], b"GET /a?q=1 HTTP/1.1\r\nhost: shadow\r\n\r\n");
        assert!(seen[2].starts_with(b"HEAD /c HTTP/1.1\r\n"));
        assert!(seen[5].ends_with(b"content-length: 4\r\n\r\nbody"));
        assert!(seen[8].starts_with(b"GET /i HTTP/1.1\r\n"));
    }

    #[tokio::test]
    async fn a_pipelined_batch_stops_at_an_answer_that_cannot_be_followed() {
        // The shadow answers the first copy and closes, as a shadow that
        // takes no pipelined requests does: the rest are not answered,
        // and the connection is not kept.
        let (addr, _) = scripted(vec![Answer {
            close: true,
            ..answer(b"HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: 2\r\n\r\nok")
        }]);
        let conns = ShadowConns::new(1, Duration::from_secs(1), 0, None);
        let reqs = [
            ready("GET", "/1", b""),
            ready("GET", "/2", b""),
            ready("GET", "/3", b""),
        ];
        let got = pipeline(&conns, &addr, &reqs)
            .await
            .expect("the first answer");
        assert_eq!(got.answered, [http::StatusCode::OK]);
        assert_eq!(got.failed, Some(ClientError::Protocol));
        assert_eq!(conns.open(&addr), (0, 0), "closed, its place free");

        // The same, closed without a word: the second answer never comes.
        let (addr, _) = scripted(vec![Answer {
            close: true,
            ..answer(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
        }]);
        let got = pipeline(&conns, &addr, &reqs)
            .await
            .expect("the first answer");
        assert_eq!(got.answered, [http::StatusCode::OK]);
        assert_eq!(got.failed, Some(ClientError::Protocol));
        assert_eq!(conns.open(&addr), (0, 0));

        // No copies: nothing is sent and no connection is opened.
        let before = conns.counts();
        let got = conns
            .lease(&addr)
            .expect("room")
            .pipeline(&Copies::new())
            .await
            .expect("nothing to send");
        assert!(got.answered.is_empty() && got.failed.is_none());
        assert_eq!(conns.counts(), before);
        assert_eq!(conns.open(&addr), (0, 0));

        // A broken answer after a good one; a body read to the close,
        // last, is answered but leaves nothing to keep; a shadow that
        // closes without a word fails the batch.
        let (addr, _) = scripted(vec![
            answer(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok"),
            Answer {
                close: true,
                ..answer(b"HTTP/1.1 2x0 Nope\r\n\r\n")
            },
            answer(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok"),
            Answer {
                close: true,
                ..answer(b"HTTP/1.1 200 OK\r\n\r\nto the close")
            },
            Answer {
                close: true,
                ..answer(b"")
            },
        ]);
        let got = pipeline(&conns, &addr, &reqs)
            .await
            .expect("the first answer");
        assert_eq!(got.answered, [http::StatusCode::OK]);
        assert_eq!(got.failed, Some(ClientError::Protocol));
        assert_eq!(conns.open(&addr), (0, 0));
        let got = pipeline(&conns, &addr, &reqs[..2]).await.expect("answers");
        assert_eq!(got.answered, [http::StatusCode::OK; 2]);
        assert_eq!(got.failed, None);
        assert_eq!(conns.open(&addr), (0, 0), "read to the close");
        assert!(pipeline(&conns, &addr, &reqs[..1]).await.is_err());
        assert_eq!(conns.open(&addr), (0, 0));
    }

    #[tokio::test]
    async fn a_pipelined_batch_goes_again_when_its_kept_connection_closed() {
        // The shadow closes each connection right after its answer
        // without saying so; the next batch finds its kept connection
        // closed and goes on a new one, as every body is here.
        let close = Answer {
            close: true,
            ..answer(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
        };
        let (addr, seen) = scripted(vec![close; 10]);
        let conns = ShadowConns::new(1, Duration::from_secs(1), 0, None);
        for i in 0..10 {
            let got = pipeline(&conns, &addr, &[ready("POST", "/", b"x")])
                .await
                .unwrap_or_else(|e| panic!("batch {i}: {e}"));
            assert_eq!(got.answered, [http::StatusCode::OK], "batch {i}");
        }
        assert_eq!(seen.lock().unwrap().len(), 10);
        assert_eq!(conns.counts().reused, 0);
        assert_eq!(conns.counts().opened, 10);
    }

    #[test]
    fn copies_refuse_what_cannot_be_framed() {
        let mut copies = Copies::new();
        let connect = Request::builder()
            .method("CONNECT")
            .uri("shadow:443")
            .body(Bytes::new())
            .unwrap();
        let short = Request::builder()
            .method("POST")
            .uri("/")
            .header(http::header::CONTENT_LENGTH, "9")
            .body(Bytes::from_static(b"abc"))
            .unwrap();
        assert_eq!(copies.push(&connect), Err(ClientError::Protocol));
        assert_eq!(copies.push(&short), Err(ClientError::Protocol));
        assert!(copies.is_empty());
        copies.push(&ready("GET", "/", b"")).unwrap();
        assert_eq!(copies.len(), 1);
        copies.clear();
        assert!(copies.is_empty());
    }

    /// How a [`gathering_shadow`] answers.
    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Answers {
        /// Every request, keeping the connection.
        All,
        /// The first request on a connection, with `connection: close`,
        /// then it closes: a shadow that does not take pipelined requests.
        FirstThenClose,
        /// Nothing: it reads and never answers.
        Never,
    }

    /// A shadow on the loopback answering as `answers` says, recording the
    /// request heads it reads and how many connections it accepted.
    async fn gathering_shadow(
        answers: Answers,
    ) -> (Arc<str>, Arc<Mutex<Vec<String>>>, Arc<AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a loopback port");
        let addr: Arc<str> = Arc::from(listener.local_addr().expect("bound").to_string());
        let heads = Arc::new(Mutex::new(Vec::new()));
        let accepted = Arc::new(AtomicUsize::new(0));
        let (seen, a) = (Arc::clone(&heads), Arc::clone(&accepted));
        tokio::spawn(async move {
            while let Ok((mut tcp, _)) = listener.accept().await {
                a.fetch_add(1, Ordering::SeqCst);
                let seen = Arc::clone(&seen);
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    'conn: while let Ok(n) = tcp.read(&mut chunk).await {
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        while let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let head: Vec<u8> = buf.drain(..end + 4).collect();
                            seen.lock()
                                .unwrap()
                                .push(String::from_utf8_lossy(&head).into_owned());
                            let answer: &[u8] = match answers {
                                Answers::All => b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok",
                                Answers::FirstThenClose => {
                                    b"HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: 2\r\n\r\nok"
                                }
                                Answers::Never => continue,
                            };
                            if tcp.write_all(answer).await.is_err() {
                                break 'conn;
                            }
                            if answers == Answers::FirstThenClose {
                                break 'conn;
                            }
                        }
                    }
                    if answers == Answers::Never {
                        // Held open, never answered, until the test ends.
                        std::future::pending::<()>().await;
                    }
                });
            }
        });
        (addr, heads, accepted)
    }

    /// A mirror of every request, with `timeout` and `max_in_flight`, to
    /// `addr` over one connection or `max_conns`, gathering `batching`.
    fn gathering_mirror(
        addr: &Arc<str>,
        max_conns: usize,
        batching: Option<Batching>,
        timeout: Duration,
        max_in_flight: usize,
    ) -> (crate::mirror::Mirror, Arc<ShadowConns>) {
        let conns = Arc::new(
            ShadowConns::new(max_conns, Duration::from_secs(1), 0, None).with_batching(batching),
        );
        let target = Arc::new(ShadowTarget::new(Arc::clone(&conns), Arc::clone(addr)));
        let policy = crate::mirror::MirrorPolicy {
            timeout,
            max_in_flight,
            ..crate::mirror::MirrorPolicy::default()
        };
        let rng = Arc::new(crate::balancer::rng::SplitMix64::new(7));
        let mirror = crate::mirror::Mirror::new(policy, target, rng).expect("a valid policy");
        (mirror, conns)
    }

    /// A GET for `path` to tee, with no body.
    fn get(path: &str) -> Request<http_body_util::Empty<Bytes>> {
        Request::builder()
            .uri(path)
            .header(http::header::HOST, "app.example.com")
            .body(http_body_util::Empty::new())
            .unwrap()
    }

    async fn until(what: &str, mut ok: impl FnMut() -> bool) {
        for _ in 0..500 {
            if ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("timed out waiting for {what}");
    }

    fn batching(max_batch: usize, window: Duration) -> Option<Batching> {
        Some(Batching { max_batch, window })
    }

    #[tokio::test]
    async fn gathered_copies_go_pipelined_on_one_lease_when_full_or_at_the_window() {
        let (addr, heads, accepted) = gathering_shadow(Answers::All).await;
        let window = Duration::from_millis(300);
        let (mirror, conns) =
            gathering_mirror(&addr, 4, batching(4, window), Duration::from_secs(5), 64);
        assert!(conns.batching().is_some());

        // Eight copies teed at once fill two batches, which go at once,
        // each on its own lease and connection, one write apiece.
        let began = Instant::now();
        for n in 0..8 {
            let req = mirror.tee(get(&format!("/full/{n}")));
            assert!(
                !req.body().mirroring(),
                "a gathered copy takes nothing of the body"
            );
        }
        until("8 answered", || mirror.stats().counts().answered == 8).await;
        assert!(began.elapsed() < window, "full batches wait for no window");
        let counts = mirror.stats().counts();
        assert_eq!(
            (counts.started, counts.gathered, counts.lost, counts.failed),
            (8, 8, 0, 0)
        );
        assert_eq!(conns.counts().batches, 2);
        assert_eq!(accepted.load(Ordering::SeqCst), 2);
        assert_eq!(mirror.in_flight(), 0);
        assert_eq!(conns.open(&addr), (2, 2), "both connections kept");

        // Three more wait for the window, then go as one batch on a kept
        // connection.
        let began = Instant::now();
        for n in 0..3 {
            let _ = mirror.tee(get(&format!("/window/{n}")));
        }
        tokio::time::sleep(window / 3).await;
        assert_eq!(
            mirror.stats().counts().answered,
            8,
            "the window is still open"
        );
        until("11 answered", || mirror.stats().counts().answered == 11).await;
        assert!(began.elapsed() >= window);
        assert_eq!(conns.counts().batches, 3);
        assert_eq!(
            accepted.load(Ordering::SeqCst),
            2,
            "a kept connection carried it"
        );
        assert_eq!(conns.counts().reused, 3 + 3 + 3);

        // Every copy reached the shadow as the copy alone would be written,
        // in the order each batch gathered them.
        let heads = heads.lock().unwrap().clone();
        assert_eq!(heads.len(), 11);
        for h in &heads {
            assert!(h.contains("\r\nhost: app.example.com-shadow\r\n"), "{h}");
            assert!(!h.to_ascii_lowercase().contains("content-length"), "{h}");
        }
        let window_paths: Vec<&str> = heads[8..]
            .iter()
            .map(|h| h.split(' ').nth(1).unwrap())
            .collect();
        assert_eq!(window_paths, ["/window/0", "/window/1", "/window/2"]);
    }

    #[tokio::test]
    async fn a_shadow_that_does_not_pipeline_answers_the_first_and_the_rest_are_lost() {
        let (addr, heads, _) = gathering_shadow(Answers::FirstThenClose).await;
        let (mirror, conns) = gathering_mirror(
            &addr,
            2,
            batching(4, Duration::from_millis(50)),
            Duration::from_secs(5),
            64,
        );
        for n in 0..4 {
            let _ = mirror.tee(get(&format!("/p/{n}")));
        }
        until("the batch told", || {
            let c = mirror.stats().counts();
            c.answered + c.lost == 4
        })
        .await;
        let counts = mirror.stats().counts();
        assert_eq!((counts.answered, counts.lost, counts.failed), (1, 3, 0));
        assert_eq!(mirror.in_flight(), 0);
        // The connection closed with the batch, and its place is free.
        until("the place given back", || conns.open(&addr) == (0, 0)).await;
        assert!(!heads.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_dead_shadow_fails_every_copy_of_its_batch() {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        let addr: Arc<str> = Arc::from(socket.local_addr().unwrap().to_string());
        let (mirror, conns) = gathering_mirror(
            &addr,
            2,
            batching(8, Duration::from_millis(5)),
            Duration::from_secs(5),
            64,
        );
        let began = Instant::now();
        for n in 0..5 {
            let _ = mirror.tee(get(&format!("/d/{n}")));
        }
        assert!(
            began.elapsed() < Duration::from_millis(50),
            "the tee never waits"
        );
        until("5 failed", || mirror.stats().counts().failed == 5).await;
        let counts = mirror.stats().counts();
        assert_eq!((counts.answered, counts.lost, counts.started), (0, 0, 5));
        assert_eq!(conns.open(&addr), (0, 0));
        assert_eq!(mirror.in_flight(), 0);
    }

    #[tokio::test]
    async fn a_stalled_batch_times_out_and_lingers_on_its_one_lease() {
        let (addr, heads, accepted) = gathering_shadow(Answers::Never).await;
        let (mirror, conns) = gathering_mirror(
            &addr,
            1,
            batching(3, Duration::from_millis(5)),
            Duration::from_millis(150),
            64,
        );
        for n in 0..3 {
            let _ = mirror.tee(get(&format!("/s/{n}")));
        }
        // The batch holds the only connection: the next copy cannot open a
        // batch of its own and is refused at once.
        let _ = mirror.tee(get("/s/refused"));
        let counts = mirror.stats().counts();
        assert_eq!((counts.started, counts.refused), (3, 1));
        until("3 timed out", || mirror.stats().counts().timed_out == 3).await;
        // Their places under max_in_flight came back at the deadline; the
        // lease lingers for the late answers.
        assert_eq!(mirror.in_flight(), 0);
        assert_eq!(conns.open(&addr), (1, 0));
        until("the shadow read the batch", || {
            heads.lock().unwrap().len() == 3
        })
        .await;
        assert_eq!(accepted.load(Ordering::SeqCst), 1);
        let counts = mirror.stats().counts();
        assert_eq!((counts.answered, counts.failed, counts.lost), (0, 0, 0));
    }

    #[tokio::test]
    async fn max_in_flight_counts_gathered_copies_and_a_body_goes_alone() {
        let (addr, heads, _) = gathering_shadow(Answers::All).await;
        let (mirror, conns) = gathering_mirror(
            &addr,
            4,
            batching(8, Duration::from_millis(100)),
            Duration::from_secs(5),
            3,
        );
        for n in 0..5 {
            let _ = mirror.tee(get(&format!("/m/{n}")));
        }
        let counts = mirror.stats().counts();
        assert_eq!(
            (counts.started, counts.overflow, counts.gathered),
            (3, 2, 3)
        );
        assert_eq!(mirror.in_flight(), 3);
        until("3 answered", || mirror.stats().counts().answered == 3).await;
        assert_eq!(mirror.in_flight(), 0);

        // A body still to come is not all here: its copy goes alone.
        let req = Request::builder()
            .method("POST")
            .uri("/with-body")
            .header(http::header::HOST, "app.example.com")
            .body(http_body_util::Full::new(Bytes::from_static(b"abc")))
            .unwrap();
        let mut req = mirror.tee(req);
        assert!(req.body().mirroring());
        use http_body_util::BodyExt;
        while req.body_mut().frame().await.is_some() {}
        until("4 answered", || mirror.stats().counts().answered == 4).await;
        let counts = mirror.stats().counts();
        assert_eq!((counts.started, counts.gathered), (4, 3));
        assert_eq!(conns.counts().batches, 1);
        assert!(
            heads
                .lock()
                .unwrap()
                .iter()
                .any(|h| h.starts_with("POST /with-body "))
        );
    }

    #[tokio::test]
    async fn a_batch_of_one_gathers_nothing() {
        let (addr, _, _) = gathering_shadow(Answers::All).await;
        let (mirror, conns) = gathering_mirror(
            &addr,
            2,
            batching(1, Duration::from_millis(5)),
            Duration::from_secs(5),
            8,
        );
        assert_eq!(conns.batching(), None);
        let _ = mirror.tee(get("/one"));
        until("1 answered", || mirror.stats().counts().answered == 1).await;
        let counts = mirror.stats().counts();
        assert_eq!((counts.started, counts.gathered), (1, 0));
        assert_eq!(conns.counts().batches, 0);
    }
}
