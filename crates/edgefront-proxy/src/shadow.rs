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
//!   idle connection, or opens one, later, on the mirror's thread.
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
use std::hash::{BuildHasherDefault, Hasher};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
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

use crate::mirror::{CopyTask, Spawn};

/// How long a copy that ran out of time keeps its HTTP/1.1 connection
/// waiting for the late answer before the connection is closed.
pub const LINGER: Duration = Duration::from_secs(5);

/// How long an idle connection is kept, as the cluster's client keeps
/// its own.
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(90);

type Sender = conn_http1::SendRequest<Body>;

/// The name of the thread [`copies`] runs on.
pub const COPIES_THREAD: &str = "edgefront-mirror";

/// How long the mirror's thread gathers copies after the first one
/// arrives before it starts them together.
pub const GATHER: Duration = Duration::from_millis(1);

/// A copy with less time than this left is started at once rather than
/// gathered, so gathering never takes more than a few percent of a
/// copy's time.
pub const GATHER_FLOOR: Duration = Duration::from_millis(50);

/// How long the mirror's thread keeps gathering, one [`GATHER`] after
/// another, once copies stop arriving. While it does, a copy handed over
/// joins the next gather without waking it, so a steady stream of copies
/// costs the primaries' workers no wake-ups, and an idle proxy's thread
/// sleeps until the next copy.
pub const STAY_AWAKE: Duration = Duration::from_millis(10);

/// The runtime every mirror's copies to an HTTP/1.1 shadow run on: a
/// single-threaded runtime on a thread of its own ([`COPIES_THREAD`]),
/// started on first use and kept for the life of the process. `None`
/// when it cannot be started, and the copies then run beside the
/// primaries as before.
///
/// One thread is enough for what it carries: a copy is a write, a read
/// and a few task polls, and every mirror holds its copies to
/// `max_in_flight` and its connections to `max_connections`, so a thread
/// that falls behind refuses copies rather than queueing them.
///
/// Copies are gathered ([`Copies`]): a copy handed over while the thread
/// sleeps wakes it, and the copies that arrive in the next [`GATHER`]
/// start with it, so the thread wakes, and sleeps again, once for a few
/// copies rather than once for each. Waking and sleeping cost a copy
/// more than its own user-space work ([docs/benchmarks/mirroring.md]).
/// The thread then keeps gathering for [`STAY_AWAKE`] after the last
/// copy, so while copies keep coming no worker has to wake it.
pub fn copies() -> Option<&'static Copies> {
    static COPIES: OnceLock<Option<Copies>> = OnceLock::new();
    COPIES.get_or_init(|| start_copies(COPIES_THREAD)).as_ref()
}

/// A runtime for copies on a new thread called `name`.
fn start_copies(name: &str) -> Option<Copies> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| tracing::warn!(error = %e, "cannot start the mirror's runtime"))
        .ok()?;
    let copies = Copies {
        handle: rt.handle().clone(),
        gathered: Arc::new(Gathered::default()),
    };
    let gathered = Arc::clone(&copies.gathered);
    std::thread::Builder::new()
        .name(name.into())
        // The hand-out runs as a task, not as block_on's own future: a
        // task spawned from block_on's future wakes the runtime's driver
        // (an eventfd write), one spawned from a task only queues it.
        .spawn(move || {
            rt.spawn(gathered.hand_out());
            rt.block_on(std::future::pending::<()>());
        })
        .map_err(|e| tracing::warn!(error = %e, "cannot start the mirror's thread"))
        .ok()?;
    Some(copies)
}

/// The mirror's thread, as a place to run copies ([`copies`]).
pub struct Copies {
    handle: Handle,
    gathered: Arc<Gathered>,
}

impl fmt::Debug for Copies {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Copies").finish_non_exhaustive()
    }
}

impl Copies {
    /// The thread's runtime, for work that is not a copy.
    pub fn handle(&self) -> &Handle {
        &self.handle
    }

    /// Copies handed over so far and the gathers that started some.
    pub fn counts(&self) -> (u64, u64) {
        (
            self.gathered.copies.load(Ordering::Relaxed),
            self.gathered.wakes.load(Ordering::Relaxed),
        )
    }

    /// The times a copy handed over woke the thread from its sleep.
    pub fn woken(&self) -> u64 {
        self.gathered.woken.load(Ordering::Relaxed)
    }
}

impl Spawn for Copies {
    /// Gathers the copy, or starts it at once when it has less than
    /// [`GATHER_FLOOR`] left.
    fn spawn(&self, task: CopyTask, deadline: tokio::time::Instant) {
        self.gathered.copies.fetch_add(1, Ordering::Relaxed);
        if !gathers(deadline.saturating_duration_since(tokio::time::Instant::now())) {
            drop(self.handle.spawn(task));
            return;
        }
        let first = {
            let mut q = self
                .gathered
                .queue
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            q.push(task);
            q.len() == 1
        };
        // Only the first copy into an empty queue can need to wake the
        // thread, and only when it has stopped gathering; the rest wait
        // for the gather that is coming. The thread clears `awake` before
        // it looks at the queue a last time, so a copy that saw it set
        // was queued in time for that look.
        if first && !self.gathered.awake.load(Ordering::SeqCst) {
            self.gathered.woken.fetch_add(1, Ordering::Relaxed);
            self.gathered.wake.notify_one();
        }
    }
}

/// Whether a copy with `left` before its deadline is gathered rather
/// than started at once.
fn gathers(left: Duration) -> bool {
    left >= GATHER_FLOOR
}

/// Copies waiting for the mirror's thread to start them.
#[derive(Default)]
struct Gathered {
    queue: Mutex<Vec<CopyTask>>,
    wake: tokio::sync::Notify,
    /// The thread is gathering, and will look at the queue again within
    /// a [`GATHER`] without being woken.
    awake: AtomicBool,
    copies: AtomicU64,
    wakes: AtomicU64,
    woken: AtomicU64,
}

impl Gathered {
    /// Runs on the mirror's thread for the life of the process: wakes
    /// when the first copy arrives, gathers for [`GATHER`], and starts
    /// what has arrived as tasks of its own runtime, which needs no wake.
    /// It goes on gathering, one [`GATHER`] after another, until none
    /// has brought a copy for [`STAY_AWAKE`], then sleeps.
    async fn hand_out(self: Arc<Self>) {
        let idle_gathers = (STAY_AWAKE.as_micros() / GATHER.as_micros()).max(1);
        let mut batch = Vec::new();
        loop {
            self.wake.notified().await;
            self.awake.store(true, Ordering::SeqCst);
            let mut idle = 0;
            while idle < idle_gathers {
                tokio::time::sleep(GATHER).await;
                std::mem::swap(&mut *self.lock(), &mut batch);
                if batch.is_empty() {
                    idle += 1;
                    continue;
                }
                idle = 0;
                self.wakes.fetch_add(1, Ordering::Relaxed);
                for task in batch.drain(..) {
                    drop(tokio::spawn(task));
                }
            }
            self.awake.store(false, Ordering::SeqCst);
            // A copy queued before `awake` was cleared did not wake the
            // thread; one queued after it did, and its permit waits in
            // `wake`. Either way the queue is not left behind.
            if !self.lock().is_empty() {
                self.wake.notify_one();
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<CopyTask>> {
        self.queue.lock().unwrap_or_else(|p| p.into_inner())
    }
}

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
    /// Idle connections and when each went idle, the latest last. Only
    /// the copies, on the mirror's thread, take and give back
    /// connections, so its lock is not contended with the workers.
    idle: Mutex<Vec<(Sender, Instant)>>,
}

impl Slots {
    fn idle(&self) -> std::sync::MutexGuard<'_, Vec<(Sender, Instant)>> {
        self.idle.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The latest idle connection still open and not idle too long,
    /// closing those that are.
    fn take_idle(&self) -> Option<Sender> {
        let mut idle = self.idle();
        while let Some((sender, since)) = idle.pop() {
            if !sender.is_closed() && since.elapsed() < IDLE_TIMEOUT {
                return Some(sender);
            }
        }
        None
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
}

/// A mirror's HTTP/1.1 connections to the endpoints of its shadow
/// cluster, at most `max_per_endpoint` to each.
pub struct ShadowConns {
    max_per_endpoint: usize,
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
}

impl fmt::Debug for ShadowConns {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShadowConns")
            .field("max_per_endpoint", &self.max_per_endpoint)
            .field("tls", &self.tls())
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
            dialer: Arc::new(Dialer {
                connect_timeout,
                max_buf: max_header_bytes.max(MIN_BUFFER),
                tls,
                opened: AtomicU64::new(0),
                reused: AtomicU64::new(0),
                refused: AtomicU64::new(0),
            }),
            endpoints: RwLock::new(HashMap::default()),
        }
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
        let slots = self.slots(endpoint);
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
            sender: None,
            kept: false,
        })
    }
}

impl Dialer {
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
    slots: Arc<Slots>,
    /// The connection, once the copy took or opened one.
    sender: Option<Sender>,
    /// Set once the connection, and its place, went back to the idle
    /// list.
    kept: bool,
}

impl fmt::Debug for Lease {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lease")
            .field("endpoint", &self.slots.address)
            .field("connected", &self.sender.is_some())
            .finish()
    }
}

impl Lease {
    /// The endpoint this lease is for.
    pub fn endpoint(&self) -> &str {
        &self.slots.address
    }

    /// Sends `req` on an idle connection to the endpoint, or on one it
    /// opens when none is idle or the idle one has since closed. The URI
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
        let idle = match self.slots.take_idle() {
            Some(mut s) => s.ready().await.is_ok().then_some(s),
            None => None,
        };
        let mut sender = match idle {
            Some(s) => {
                self.slots.dialer.reused.fetch_add(1, Ordering::Relaxed);
                s
            }
            None => self.slots.dialer.connect(&self.slots.address).await?,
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
        // through an exchange.
        self.sender = None;
        self.slots.end();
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
            // The connection goes to the idle list before the place is
            // given back, so a lease that finds room finds it there too.
            lease.kept = true;
            if !sender.is_closed() {
                lease.slots.idle().push((sender, Instant::now()));
            }
            lease.slots.end();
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

    /// Where and when a copy handed to `copies` with `left` before its
    /// deadline ran.
    fn ran_after(
        copies: &Copies,
        left: Duration,
    ) -> std::sync::mpsc::Receiver<(Option<String>, std::thread::ThreadId, Instant)> {
        let (tx, rx) = std::sync::mpsc::channel();
        copies.spawn(
            Box::pin(async move {
                let me = std::thread::current();
                let _ = tx.send((me.name().map(str::to_owned), me.id(), Instant::now()));
            }),
            tokio::time::Instant::now() + left,
        );
        rx
    }

    fn ran_on(copies: &Copies, left: Duration) -> (Option<String>, std::thread::ThreadId) {
        let (name, id, _) = ran_after(copies, left)
            .recv_timeout(Duration::from_secs(5))
            .expect("the copies' runtime runs its tasks");
        (name, id)
    }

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
        // room for two connections, as the workers lease and the mirror's
        // thread sends: the shadow never sees a third connection, every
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

    #[test]
    fn copies_run_on_one_thread_of_their_own() {
        let copies = copies().expect("the copies' runtime starts");
        let (name, id) = ran_on(copies, Duration::from_secs(1));
        assert_eq!(name.as_deref(), Some(COPIES_THREAD));
        assert_ne!(id, std::thread::current().id());
        // Every call hands out the same runtime, on the same thread,
        // whether the copy is gathered or started at once.
        let again = super::copies().expect("the copies' runtime is kept");
        assert_eq!(ran_on(again, Duration::from_secs(1)).1, id);
        assert_eq!(ran_on(again, Duration::from_millis(1)).1, id);
        // It has timers and I/O, for deadlines and connections.
        let (tx, rx) = std::sync::mpsc::channel();
        copies.handle().spawn(async move {
            tokio::time::sleep(Duration::from_millis(1)).await;
            let bound = tokio::net::TcpListener::bind("127.0.0.1:0").await.is_ok();
            let _ = tx.send(bound);
        });
        assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(true));
    }

    #[test]
    fn copies_handed_over_together_start_on_one_wake() {
        let copies = copies().expect("the copies' runtime starts");
        // Other tests share the thread, so retry until a burst of copies
        // lands in a gather of its own.
        for _ in 0..20 {
            let (handed, wakes) = copies.counts();
            let sent = Instant::now();
            let runs: Vec<_> = (0..8)
                .map(|_| ran_after(copies, Duration::from_secs(1)))
                .collect();
            let ran: Vec<_> = runs
                .iter()
                .map(|r| {
                    r.recv_timeout(Duration::from_secs(5))
                        .expect("each copy runs")
                })
                .collect();
            for (name, _, at) in &ran {
                assert_eq!(name.as_deref(), Some(COPIES_THREAD));
                // Gathered for about GATHER, never near the copy's second.
                assert!(at.duration_since(sent) < Duration::from_millis(500));
            }
            let (handed_now, wakes_now) = copies.counts();
            if handed_now - handed == 8 && wakes_now - wakes == 1 {
                return;
            }
        }
        panic!("eight copies handed over at once never started on one wake");
    }

    /// Waits until `copies` has run `n` copies handed over with `ran`.
    fn all_ran(rx: &std::sync::mpsc::Receiver<String>, n: usize) {
        for i in 0..n {
            let name = rx
                .recv_timeout(Duration::from_secs(5))
                .unwrap_or_else(|_| panic!("copy {i} of {n} never ran"));
            assert!(name.starts_with("test-copies"), "{name}");
        }
    }

    fn hand(copies: &Copies, tx: &std::sync::mpsc::Sender<String>) {
        let tx = tx.clone();
        copies.spawn(
            Box::pin(async move {
                let name = std::thread::current().name().map(str::to_owned);
                let _ = tx.send(name.unwrap_or_default());
            }),
            tokio::time::Instant::now() + Duration::from_secs(1),
        );
    }

    #[test]
    fn a_steady_stream_of_copies_wakes_the_thread_about_once() {
        let copies = start_copies("test-copies-steady").expect("a copies runtime starts");
        let (tx, rx) = std::sync::mpsc::channel();
        // A copy every 250 us for 30 ms: the thread, gathering every
        // GATHER while copies come, never goes back to sleep, so the
        // workers wake it once rather than once a gather. It sleeps only
        // after STAY_AWAKE with nothing queued, so each gap that long the
        // test thread was held off the CPU for may cost one wake more.
        // A copy is queued between `start` and `end` of its hand-over, so
        // the time from one's start to the next one's end bounds the gap.
        let mut long_gaps = 0;
        let mut last_start = Instant::now();
        for _ in 0..120 {
            let start = Instant::now();
            hand(&copies, &tx);
            if Instant::now().duration_since(last_start) >= STAY_AWAKE {
                long_gaps += 1;
            }
            last_start = start;
            std::thread::sleep(Duration::from_micros(250));
        }
        all_ran(&rx, 120);
        let (handed, gathers) = copies.counts();
        assert_eq!(handed, 120);
        assert!(gathers >= 2, "{gathers} gathers");
        let woken = copies.woken();
        assert!(
            (1..=1 + long_gaps).contains(&woken),
            "woken {woken} times for 120 copies with {long_gaps} gaps of STAY_AWAKE"
        );

        // Once copies stop for STAY_AWAKE the thread sleeps, and the next
        // copy wakes it and still runs at once.
        let asleep = Instant::now();
        while copies.gathered.awake.load(Ordering::SeqCst) {
            assert!(
                asleep.elapsed() < Duration::from_secs(5),
                "the thread never sleeps"
            );
            std::thread::sleep(STAY_AWAKE);
        }
        let sent = Instant::now();
        hand(&copies, &tx);
        all_ran(&rx, 1);
        assert!(sent.elapsed() < Duration::from_millis(500));
        assert_eq!(copies.woken(), woken + 1);
    }

    #[test]
    fn copies_racing_the_thread_to_sleep_are_never_left_behind() {
        let copies = Arc::new(start_copies("test-copies-race").expect("a copies runtime starts"));
        let (tx, rx) = std::sync::mpsc::channel();
        // Gaps from nothing to past STAY_AWAKE, so copies land in every
        // part of the thread's cycle, the moment it goes to sleep among
        // them, from four threads at once.
        let senders: Vec<_> = (0..4u64)
            .map(|t| {
                let (copies, tx) = (Arc::clone(&copies), tx.clone());
                std::thread::spawn(move || {
                    let mut x = t + 1;
                    for _ in 0..60 {
                        hand(&copies, &tx);
                        x = x
                            .wrapping_mul(6364136223846793005)
                            .wrapping_add(1442695040888963407);
                        let gap = (x >> 33) % (STAY_AWAKE.as_micros() as u64 * 3 / 2);
                        std::thread::sleep(Duration::from_micros(gap));
                    }
                })
            })
            .collect();
        for s in senders {
            s.join().unwrap();
        }
        all_ran(&rx, 240);
        assert_eq!(copies.counts().0, 240);
        assert!(copies.woken() >= 1);
    }

    #[test]
    fn a_copy_short_of_time_starts_without_waiting_for_a_gather() {
        // Gathering takes at most GATHER of the copy's time, and only from
        // copies with twenty times that and more left.
        assert!(GATHER_FLOOR >= GATHER * 20);
        assert!(gathers(Duration::from_secs(1)));
        assert!(gathers(GATHER_FLOOR));
        assert!(!gathers(GATHER_FLOOR - Duration::from_nanos(1)));
        assert!(!gathers(Duration::ZERO));
        // Such a copy still runs on the mirror's thread.
        let copies = copies().expect("the copies' runtime starts");
        let (name, _, _) = ran_after(copies, GATHER_FLOOR / 2)
            .recv_timeout(Duration::from_secs(5))
            .expect("the copy runs");
        assert_eq!(name.as_deref(), Some(COPIES_THREAD));
    }
}
