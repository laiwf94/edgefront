//! The decision service: edgefront's limiter answering other proxies over
//! the network. Its first front end is Envoy's rate limit service API,
//! `envoy.service.ratelimit.v3`, whose messages are in [`proto`] and whose
//! gRPC service is [`rls`], answering from the config files of an
//! envoyproxy/ratelimit deployment loaded by [`rls_config`]. [`resp`] is
//! the wire layer of the Redis front end: RESP2 and RESP3 with
//! pipelining, bounded buffers, `HELLO` negotiation and `MULTI`
//! transactions; [`resp_cmds`] answers its commands (redis-cell's
//! `CL.THROTTLE`, `INCR` and `EXPIRE` windows) from an in-process
//! keyspace, so Redis limiter clients get decisions with no Redis to run.
//! [`http_api`] is the HTTP JSON front end, `POST /v1/decide` and
//! `/v1/decide/batch`, answering from the same engine as [`rls`].
//!
//! # The shared listener
//!
//! [`DecisionServer`] is the one listener every decision front end sits
//! behind. It serves HTTP/1.1 and HTTP/2 (with prior knowledge in
//! cleartext, or over ALPN with TLS) on edgefront-core's listener, so the
//! timeouts, header limits, HTTP/2 settings, graceful drain and TLS of the
//! proxy's listener apply unchanged. Each [`Frontend`] owns a path prefix:
//! [`rls::RateLimitService`] owns
//! `/envoy.service.ratelimit.v3.RateLimitService/`, and the HTTP JSON API,
//! [`http_api::HttpApi`], takes `/v1/` beside it. The server itself answers two more paths:
//!
//! - `GET /healthcheck`: `200 OK` while serving and `503` once shutdown has
//!   begun, so a balancer stops sending before the drain ends, as
//!   envoyproxy/ratelimit's own health check does.
//! - `GET /metrics`: the families below in the Prometheus text format.
//!
//! A request for any other path gets `404`, or `UNIMPLEMENTED` when it is
//! a gRPC call.
//!
//! # TLS
//!
//! [`tls_acceptor`] loads a certificate and key, and optionally a client
//! CA, into the proxy's TLS listener (`edgefront_core::tls`): TLS 1.2 and
//! 1.3 with the `modern` suites, `h2` offered ahead of `http/1.1`, the
//! handshake run off the accept loop under a timeout and a cap on how many
//! run at once. With a client CA every client must present a certificate
//! that chains to it, as with envoyproxy/ratelimit's
//! `GRPC_CLIENT_TLS_CACERT`; [`ServiceOptions::client_san`] further
//! requires a DNS or URI subject alternative name, as its
//! `GRPC_CLIENT_TLS_SAN` does, and a request on a connection whose
//! certificate lacks it is refused (`PERMISSION_DENIED`, or `403`).
//!
//! # Admission control
//!
//! A request is read whole first, up to
//! [`ServiceOptions::max_request_bytes`] and within
//! [`ServiceOptions::body_timeout`], so a slow client holds only its own
//! stream and never a decision slot. A body still on its way is timed on
//! one coarse clock the server shares, ticking a tenth of the timeout
//! (at most once a second), rather than on a timer of its own: arming a
//! timer per call took the runtime's timer lock twice and often woke a
//! parked thread, for a body that arrives microseconds later. So a body
//! gets at least the timeout and at most a tenth more. Then it must be
//! admitted:
//!
//! - at most [`Admission::max_in_flight`] decisions run at once;
//! - past that, at most [`Admission::max_queued`] wait for a slot, each
//!   for at most [`Admission::queue_timeout`], or less when its gRPC
//!   deadline (`grpc-timeout`) is sooner;
//! - anything else is refused at once: `UNAVAILABLE` for gRPC, which
//!   Envoy's filter treats as its failure mode says, or `503` with
//!   `Retry-After: 1`.
//!
//! A body over the limit is `RESOURCE_EXHAUSTED` (`413`), one that does not
//! arrive in time `DEADLINE_EXCEEDED` (`408`), and one the client abandons
//! `CANCELLED` (`400`).
//!
//! # Metrics
//!
//! | family | type | labels |
//! |---|---|---|
//! | `edgefront_decision_requests_total` | counter | `frontend`, `outcome` = [`Outcome`] |
//! | `edgefront_decision_duration_seconds` | histogram | `frontend` |
//! | `edgefront_decision_in_flight` | gauge | |
//! | `edgefront_decision_queued` | gauge | |
//! | `edgefront_decision_connections_total` | counter | |
//! | `edgefront_decision_tls_handshakes_total` | counter | `result` = `ok`, `timeout`, `error` |
//! | `edgefront_decision_tls_handshake_duration_seconds` | histogram | |
//!
//! Every front end's series exist at zero from the moment it is added.
//! The duration runs from a request's last byte to its answer, so it
//! includes any wait for admission; refused requests are counted but not
//! timed.

pub mod http_api;
pub mod proto;
pub mod resp;
pub mod resp_cmds;
pub mod resp_server;
pub mod rls;
pub mod rls_config;

use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::Weak;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use bytes::Bytes;
use edgefront_core::config::{
    Certificate, CipherSuite, ClientAuth, Http2, Ocsp, Tls, TlsVersion, defaults,
};
use edgefront_core::h2::Settings;
use edgefront_core::http1::BoxError;
use edgefront_core::listener::{Handler, ServeReport, ServerLimits, serve, serve_tls};
use edgefront_core::telemetry::metrics::{CONTENT_TYPE, Counter, Histogram, Registry, labels};
use edgefront_core::tls::{Acceptor, HandshakeResult, Shared, Snapshot, Store, TlsInfo};
use http::{HeaderValue, Method, Request, Response, StatusCode, header};
use http_body_util::{BodyExt, Limited};
use hyper::body::{Frame, Incoming, SizeHint};
use tokio::net::TcpListener;
use tokio::sync::{Notify, Semaphore, SemaphorePermit};
use tonic::Status;

/// The body every response of the decision service carries: nothing,
/// whole bytes ([`full`]), one gRPC message answered `OK`
/// ([`Body::grpc_ok`]), or any body tonic answers with. The first three
/// are written without boxing, which a front end answering every call
/// with one of them saves an allocation on.
#[derive(Debug, Default)]
pub struct Body(BodyKind);

#[derive(Debug, Default)]
enum BodyKind {
    #[default]
    Empty,
    /// The bytes, until written.
    Bytes(Option<Bytes>),
    /// A framed gRPC message, until written, then `grpc-status: 0` in the
    /// trailers unless they have been written.
    GrpcOk {
        message: Option<Bytes>,
        ended: bool,
    },
    Tonic(tonic::body::Body),
}

impl Body {
    /// A unary gRPC answer: `framed`, a length-prefixed message, as the
    /// one data frame, then trailers with `grpc-status: 0`, as tonic ends
    /// a call that succeeded.
    pub fn grpc_ok(framed: Bytes) -> Body {
        Body(BodyKind::GrpcOk {
            message: Some(framed),
            ended: false,
        })
    }
}

impl From<tonic::body::Body> for Body {
    fn from(body: tonic::body::Body) -> Body {
        Body(BodyKind::Tonic(body))
    }
}

impl hyper::body::Body for Body {
    type Data = Bytes;
    type Error = Status;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Status>>> {
        Poll::Ready(match &mut self.get_mut().0 {
            BodyKind::Empty => None,
            BodyKind::Bytes(bytes) => bytes.take().map(|b| Ok(Frame::data(b))),
            BodyKind::GrpcOk { message, ended } => match message.take() {
                Some(m) => Some(Ok(Frame::data(m))),
                None if *ended => None,
                None => {
                    *ended = true;
                    let mut trailers = http::HeaderMap::with_capacity(1);
                    trailers.insert(Status::GRPC_STATUS, HeaderValue::from_static("0"));
                    Some(Ok(Frame::trailers(trailers)))
                }
            },
            BodyKind::Tonic(body) => return Pin::new(body).poll_frame(cx),
        })
    }

    fn is_end_stream(&self) -> bool {
        match &self.0 {
            BodyKind::Empty => true,
            BodyKind::Bytes(bytes) => bytes.is_none(),
            BodyKind::GrpcOk { ended, .. } => *ended,
            BodyKind::Tonic(body) => body.is_end_stream(),
        }
    }

    fn size_hint(&self) -> SizeHint {
        match &self.0 {
            BodyKind::Empty => SizeHint::with_exact(0),
            BodyKind::Bytes(bytes) => {
                SizeHint::with_exact(bytes.as_ref().map_or(0, |b| b.len() as u64))
            }
            // As tonic's: trailers follow, so no length is promised.
            BodyKind::GrpcOk { .. } => SizeHint::default(),
            BodyKind::Tonic(body) => body.size_hint(),
        }
    }
}

/// A front end's answer in progress.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// How a decision request ended, the `outcome` label of
/// `edgefront_decision_requests_total`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Outcome {
    /// Decided, and allowed.
    Ok,
    /// Decided, and over a limit.
    OverLimit,
    /// The request could not be decided as sent: malformed, missing a
    /// domain or descriptors, over the size limit, or for no method.
    Invalid,
    /// The service failed to answer a valid request.
    Error,
    /// Not admitted: too many decisions running and waiting, or the body
    /// did not arrive in time.
    Refused,
    /// The client's certificate lacks the required name.
    Denied,
}

impl Outcome {
    /// Every outcome, in the order their series are created.
    pub const ALL: [Outcome; 6] = [
        Outcome::Ok,
        Outcome::OverLimit,
        Outcome::Invalid,
        Outcome::Error,
        Outcome::Refused,
        Outcome::Denied,
    ];

    /// The label value.
    pub fn as_str(self) -> &'static str {
        match self {
            Outcome::Ok => "ok",
            Outcome::OverLimit => "over_limit",
            Outcome::Invalid => "invalid",
            Outcome::Error => "error",
            Outcome::Refused => "refused",
            Outcome::Denied => "denied",
        }
    }

    /// The outcome stored as `n` by `outcome as u8`; anything else is an
    /// error.
    pub fn from_u8(n: u8) -> Outcome {
        Outcome::ALL
            .into_iter()
            .find(|o| *o as u8 == n)
            .unwrap_or(Outcome::Error)
    }
}

/// What a front end's refusals look like on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    /// gRPC: `200` with `grpc-status` and `grpc-message`.
    Grpc,
    /// Plain HTTP status codes.
    Http,
}

/// A front end's answer to one request.
pub struct Answer {
    pub response: Response<Body>,
    pub outcome: Outcome,
}

/// One way of asking for a decision, served on the shared listener.
pub trait Frontend: Send + Sync + 'static {
    /// The `frontend` label of its metrics, such as `rls`.
    fn name(&self) -> &'static str;

    /// The path prefix of the requests it serves, such as
    /// `/envoy.service.ratelimit.v3.RateLimitService/`.
    fn path_prefix(&self) -> &str;

    /// How the server writes the refusals it makes for this front end.
    fn protocol(&self) -> Protocol;

    /// Answers one admitted request, its body read whole.
    fn call(&self, req: Request<Bytes>) -> BoxFuture<'_, Answer>;

    /// Answers `req` at once when the front end can without waiting on
    /// anything, as a decision from in-process counters can, sparing the
    /// boxed future of [`call`](Self::call); `None` hands it to `call`.
    /// The default always does.
    fn answer_now(&self, req: &Request<Bytes>) -> Option<Answer> {
        let _ = req;
        None
    }
}

/// The limits [`DecisionServer`] admits decisions under. See the module
/// docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Admission {
    /// Decisions running at once.
    pub max_in_flight: usize,
    /// Requests waiting for a slot; 0 refuses at once when all are taken.
    pub max_queued: usize,
    /// The longest a request waits for a slot.
    pub queue_timeout: Duration,
}

impl Default for Admission {
    /// 1,024 decisions at once, 4,096 more waiting up to 100 ms: a
    /// decision takes microseconds, so a full queue means the node is
    /// overloaded and an early refusal serves the caller better than a
    /// late answer.
    fn default() -> Self {
        Admission {
            max_in_flight: 1024,
            max_queued: 4096,
            queue_timeout: Duration::from_millis(100),
        }
    }
}

/// How a [`DecisionServer`] serves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServiceOptions {
    pub admission: Admission,
    /// The largest request body read; a larger one is refused.
    pub max_request_bytes: usize,
    /// How long a request's body may take to arrive once its head has.
    pub body_timeout: Duration,
    /// A name every TLS client's certificate must carry among its DNS or
    /// URI subject alternative names; `None` accepts any certificate the
    /// client CA verified, and plain connections are never checked.
    pub client_san: Option<String>,
}

impl Default for ServiceOptions {
    /// 1 MiB bodies within 10 seconds, the default admission, any client.
    fn default() -> Self {
        ServiceOptions {
            admission: Admission::default(),
            max_request_bytes: 1 << 20,
            body_timeout: Duration::from_secs(10),
            client_san: None,
        }
    }
}

/// The listener limits the decision service runs with by default: the
/// proxy listener's, with HTTP/2 on, in cleartext too, as gRPC clients
/// such as Envoy connect with prior knowledge.
pub fn server_limits() -> ServerLimits {
    ServerLimits {
        http2: Some(Settings::from(&Http2 {
            cleartext: true,
            ..Http2::default()
        })),
        ..ServerLimits::default()
    }
}

/// The certificate files of a TLS listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsFiles {
    /// The PEM certificate chain, leaf first.
    pub cert_file: String,
    /// Its PEM private key.
    pub key_file: String,
    /// The CAs client certificates must chain to; with it every client
    /// must present one.
    pub client_ca_file: Option<String>,
}

/// The `modern` TLS 1.2 suites, as the proxy's `tls` block names them.
const MODERN: [CipherSuite; 6] = [
    CipherSuite {
        id: 0xc02b,
        name: "TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256",
    },
    CipherSuite {
        id: 0xc02f,
        name: "TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256",
    },
    CipherSuite {
        id: 0xc02c,
        name: "TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384",
    },
    CipherSuite {
        id: 0xc030,
        name: "TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384",
    },
    CipherSuite {
        id: 0xcca9,
        name: "TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256",
    },
    CipherSuite {
        id: 0xcca8,
        name: "TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256",
    },
];

/// The proxy's `tls` block for `files`: TLS 1.2 minimum with the modern
/// suites, the default handshake timeout and concurrency, no OCSP
/// stapling (nothing would fetch the responses) and no ACME.
pub fn tls_config(files: &TlsFiles) -> Tls {
    Tls {
        certificates: vec![Certificate {
            cert_file: files.cert_file.clone(),
            key_file: files.key_file.clone(),
            server_names: None,
        }],
        min_version: TlsVersion::Tls12,
        cipher_suites: Some(MODERN.to_vec()),
        handshake_timeout: defaults::HANDSHAKE_TIMEOUT,
        max_concurrent_handshakes: defaults::MAX_CONCURRENT_HANDSHAKES,
        strict_sni: false,
        ocsp: Ocsp {
            stapling: false,
            responder: None,
        },
        client_auth: files.client_ca_file.as_ref().map(|ca| ClientAuth {
            ca_file: ca.clone(),
            required: true,
        }),
        acme: None,
    }
}

/// Loads `files` into an acceptor for [`DecisionServer::serve`], offering
/// `h2` and `http/1.1`.
pub fn tls_acceptor(files: &TlsFiles) -> Result<Arc<Acceptor>, String> {
    let shared = Shared {
        http2: true,
        ..Shared::default()
    };
    let snapshot = Snapshot::load_with(&tls_config(files), &shared).map_err(|e| e.to_string())?;
    Ok(Acceptor::new(Store::new(Arc::new(snapshot)), None))
}

/// Admission's state: the slots and the requests waiting for one.
#[derive(Debug)]
struct Gate {
    limits: Admission,
    slots: Semaphore,
    queued: AtomicUsize,
}

/// Gives back a queue place when dropped, admitted or not.
struct Queued<'a>(&'a AtomicUsize);

impl Drop for Queued<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Gate {
    fn new(limits: Admission) -> Gate {
        Gate {
            limits,
            slots: Semaphore::new(limits.max_in_flight.min(Semaphore::MAX_PERMITS)),
            queued: AtomicUsize::new(0),
        }
    }

    /// A decision slot, waiting at most the queue timeout or `deadline`,
    /// whichever is sooner; `None` when refused.
    async fn admit(&self, deadline: Option<Duration>) -> Option<SemaphorePermit<'_>> {
        if let Ok(permit) = self.slots.try_acquire() {
            return Some(permit);
        }
        let wait = deadline.map_or(self.limits.queue_timeout, |d| {
            d.min(self.limits.queue_timeout)
        });
        if wait.is_zero() {
            return None;
        }
        if self.queued.fetch_add(1, Ordering::Relaxed) >= self.limits.max_queued {
            self.queued.fetch_sub(1, Ordering::Relaxed);
            return None;
        }
        let _place = Queued(&self.queued);
        match tokio::time::timeout(wait, self.slots.acquire()).await {
            Ok(Ok(permit)) => Some(permit),
            _ => None,
        }
    }

    fn in_flight(&self) -> usize {
        self.limits
            .max_in_flight
            .min(Semaphore::MAX_PERMITS)
            .saturating_sub(self.slots.available_permits())
    }

    fn queued(&self) -> usize {
        self.queued.load(Ordering::Relaxed)
    }
}

/// The coarse clock request bodies are timed on. See the module docs.
///
/// A body that is not whole on its first poll waits for
/// [`notify`](Self::notify), which a ticker task fires each tick after
/// advancing `epoch`; it gives up once `epoch` reaches the tick its
/// deadline falls in. The ticker is started by the first body that waits
/// and stops on a tick that finds none waiting, so an idle server keeps
/// no task awake, and with the server gone.
#[derive(Debug)]
struct BodyClock {
    tick: Duration,
    /// Ticks since the clock started.
    epoch: AtomicU64,
    notify: Notify,
    /// Bodies waiting now.
    waiting: AtomicUsize,
    /// Whether a ticker task runs.
    running: AtomicBool,
}

/// Leaves a body's place among the waiting when dropped.
struct Waiting<'a>(&'a AtomicUsize);

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl BodyClock {
    /// A clock for bodies given `timeout`: a tenth of it a tick, between
    /// a millisecond and a second.
    fn new(timeout: Duration) -> Arc<BodyClock> {
        Arc::new(BodyClock {
            tick: (timeout / 10).clamp(Duration::from_millis(1), Duration::from_secs(1)),
            epoch: AtomicU64::new(0),
            notify: Notify::new(),
            waiting: AtomicUsize::new(0),
            running: AtomicBool::new(false),
        })
    }

    /// The ticks to wait for at least `timeout` to pass: the current
    /// tick is already part gone.
    fn ticks(&self, timeout: Duration) -> u64 {
        let tick = self.tick.as_nanos().max(1);
        u64::try_from(timeout.as_nanos().div_ceil(tick))
            .unwrap_or(u64::MAX)
            .saturating_add(1)
    }

    /// `body` read whole, or `None` when at least `timeout` passes first.
    async fn within<F: Future>(self: &Arc<Self>, timeout: Duration, body: F) -> Option<F::Output> {
        let mut body = std::pin::pin!(body);
        // Most bodies are whole when the request arrives: no clock at all.
        if let Poll::Ready(out) =
            std::future::poll_fn(|cx| Poll::Ready(body.as_mut().poll(cx))).await
        {
            return Some(out);
        }
        // SeqCst on `waiting` and `running`: see `run`.
        self.waiting.fetch_add(1, Ordering::SeqCst);
        let _waiting = Waiting(&self.waiting);
        let deadline = self
            .epoch
            .load(Ordering::SeqCst)
            .saturating_add(self.ticks(timeout));
        if !self.running.swap(true, Ordering::SeqCst) {
            tokio::spawn(BodyClock::run(Arc::downgrade(self), self.tick));
        }
        loop {
            // Registered before the epoch is read, so a tick between the
            // two still wakes this body.
            let tick = self.notify.notified();
            let mut tick = std::pin::pin!(tick);
            tick.as_mut().enable();
            if self.epoch.load(Ordering::SeqCst) >= deadline {
                return None;
            }
            tokio::select! {
                biased;
                out = body.as_mut() => return Some(out),
                () = tick => {}
            }
        }
    }

    /// Ticks until a tick finds no body waiting, or the clock is gone.
    async fn run(clock: Weak<BodyClock>, tick: Duration) {
        let mut interval = tokio::time::interval_at(tokio::time::Instant::now() + tick, tick);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            interval.tick().await;
            let Some(clock) = clock.upgrade() else {
                return;
            };
            clock.epoch.fetch_add(1, Ordering::SeqCst);
            clock.notify.notify_waiters();
            if clock.waiting.load(Ordering::SeqCst) == 0 {
                // Stop, unless a body started waiting meanwhile. One that
                // swaps `running` after the store below finds it false
                // and starts a ticker, and this one stops; one that
                // swapped it before is counted in the second load, and
                // this one carries on.
                clock.running.store(false, Ordering::SeqCst);
                if clock.waiting.load(Ordering::SeqCst) == 0
                    || clock.running.swap(true, Ordering::SeqCst)
                {
                    return;
                }
            }
        }
    }

    /// Whether a ticker task runs.
    #[cfg(test)]
    fn ticking(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

/// A front end and the handles of its series.
struct Mounted {
    frontend: Arc<dyn Frontend>,
    outcomes: [Arc<Counter>; Outcome::ALL.len()],
    duration: Arc<Histogram>,
}

impl Mounted {
    fn count(&self, outcome: Outcome) {
        self.outcomes[outcome as usize].inc();
    }
}

const REQUESTS: &str = "edgefront_decision_requests_total";
const DURATION: &str = "edgefront_decision_duration_seconds";
const CONNECTIONS: &str = "edgefront_decision_connections_total";
const HANDSHAKES: &str = "edgefront_decision_tls_handshakes_total";
const HANDSHAKE_DURATION: &str = "edgefront_decision_tls_handshake_duration_seconds";

/// The path of the health check.
pub const HEALTH_PATH: &str = "/healthcheck";

/// The path of the metrics.
pub const METRICS_PATH: &str = "/metrics";

/// Why a request was turned away before its front end saw it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    Overloaded,
    TooLarge,
    BodyTimeout,
    BodyAborted,
    Denied,
}

impl Refusal {
    fn outcome(self) -> Outcome {
        match self {
            Refusal::Overloaded | Refusal::BodyTimeout => Outcome::Refused,
            Refusal::TooLarge | Refusal::BodyAborted => Outcome::Invalid,
            Refusal::Denied => Outcome::Denied,
        }
    }

    fn response(self, protocol: Protocol) -> Response<Body> {
        let (code, http, message) = match self {
            Refusal::Overloaded => (
                tonic::Code::Unavailable,
                StatusCode::SERVICE_UNAVAILABLE,
                "decision service overloaded",
            ),
            Refusal::TooLarge => (
                tonic::Code::ResourceExhausted,
                StatusCode::PAYLOAD_TOO_LARGE,
                "request body too large",
            ),
            Refusal::BodyTimeout => (
                tonic::Code::DeadlineExceeded,
                StatusCode::REQUEST_TIMEOUT,
                "request body not received in time",
            ),
            Refusal::BodyAborted => (
                tonic::Code::Cancelled,
                StatusCode::BAD_REQUEST,
                "request body not received",
            ),
            Refusal::Denied => (
                tonic::Code::PermissionDenied,
                StatusCode::FORBIDDEN,
                "client certificate does not carry the required name",
            ),
        };
        let mut response = match protocol {
            Protocol::Grpc => Status::new(code, message).into_http(),
            Protocol::Http => text(http, message),
        };
        if self == Refusal::Overloaded && protocol == Protocol::Http {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
        }
        response
    }
}

/// A plain-text response.
fn text(status: StatusCode, body: &str) -> Response<Body> {
    let mut r = Response::new(full(format!("{body}\n")));
    *r.status_mut() = status;
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    r
}

/// Whether a request is a gRPC call, by its content type.
fn is_grpc<B>(req: &Request<B>) -> bool {
    req.headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/grpc"))
}

/// A gRPC deadline from a `grpc-timeout` value: at most eight digits and
/// a unit, `H`, `M`, `S`, `m`, `u` or `n`.
pub fn grpc_timeout(value: &str) -> Option<Duration> {
    let digits = value.get(..value.len().checked_sub(1)?)?;
    if digits.is_empty() || digits.len() > 8 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u64 = digits.parse().ok()?;
    Some(match &value[digits.len()..] {
        "H" => Duration::from_secs(n * 3600),
        "M" => Duration::from_secs(n * 60),
        "S" => Duration::from_secs(n),
        "m" => Duration::from_millis(n),
        "u" => Duration::from_micros(n),
        "n" => Duration::from_nanos(n),
        _ => return None,
    })
}

/// The listener every decision front end shares. See the module docs.
pub struct DecisionServer {
    options: ServiceOptions,
    frontends: Vec<Mounted>,
    gate: Arc<Gate>,
    bodies: Arc<BodyClock>,
    registry: Arc<Registry>,
    connections: Arc<Counter>,
    draining: AtomicBool,
}

impl std::fmt::Debug for DecisionServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecisionServer")
            .field("options", &self.options)
            .field(
                "frontends",
                &self
                    .frontends
                    .iter()
                    .map(|m| m.frontend.name())
                    .collect::<Vec<_>>(),
            )
            .field("in_flight", &self.gate.in_flight())
            .field("queued", &self.gate.queued())
            .finish_non_exhaustive()
    }
}

impl DecisionServer {
    /// A server with no front ends yet.
    pub fn new(options: ServiceOptions) -> DecisionServer {
        let registry = Arc::new(Registry::new());
        let gate = Arc::new(Gate::new(options.admission));
        let g = gate.clone();
        registry.gauge(
            "edgefront_decision_in_flight",
            "Decisions running now.",
            move || g.in_flight() as f64,
        );
        let g = gate.clone();
        registry.gauge(
            "edgefront_decision_queued",
            "Decision requests waiting for admission.",
            move || g.queued() as f64,
        );
        let connections = registry.counter(
            CONNECTIONS,
            "",
            "Connections accepted by the decision listener.",
        );
        DecisionServer {
            bodies: BodyClock::new(options.body_timeout),
            options,
            frontends: Vec::new(),
            gate,
            registry,
            connections,
            draining: AtomicBool::new(false),
        }
    }

    /// Adds `frontend`, with its series at zero.
    ///
    /// # Panics
    ///
    /// If its path prefix does not start with `/`, or overlaps one already
    /// added or a path the server answers itself.
    #[must_use]
    pub fn with_frontend(mut self, frontend: impl Frontend) -> DecisionServer {
        let prefix = frontend.path_prefix();
        assert!(
            prefix.starts_with('/'),
            "path prefix {prefix:?} must start with /"
        );
        for own in [HEALTH_PATH, METRICS_PATH] {
            assert!(
                !own.starts_with(prefix) && !prefix.starts_with(own),
                "path prefix {prefix:?} overlaps {own}"
            );
        }
        for m in &self.frontends {
            let other = m.frontend.path_prefix();
            assert!(
                !other.starts_with(prefix) && !prefix.starts_with(other),
                "path prefix {prefix:?} overlaps {other:?} of {}",
                m.frontend.name()
            );
        }
        let name = frontend.name();
        let outcomes = Outcome::ALL.map(|o| {
            self.registry.counter(
                REQUESTS,
                &labels(&[("frontend", name), ("outcome", o.as_str())]),
                "Decision requests by front end and outcome.",
            )
        });
        let duration = self.registry.histogram(
            DURATION,
            &labels(&[("frontend", name)]),
            "Time from a decision request's last byte to its answer, in seconds.",
        );
        self.frontends.push(Mounted {
            frontend: Arc::new(frontend),
            outcomes,
            duration,
        });
        self
    }

    /// The registry `/metrics` renders, for families of the front ends'
    /// own.
    pub fn registry(&self) -> &Arc<Registry> {
        &self.registry
    }

    pub fn options(&self) -> &ServiceOptions {
        &self.options
    }

    /// Decisions running now.
    pub fn in_flight(&self) -> usize {
        self.gate.in_flight()
    }

    /// Requests waiting for admission now.
    pub fn queued(&self) -> usize {
        self.gate.queued()
    }

    /// Whether shutdown has begun.
    pub fn draining(&self) -> bool {
        self.draining.load(Ordering::Relaxed)
    }

    /// Serves on `listener`, with every connection's TLS handshake run by
    /// `tls` first when it is set, until `shutdown` resolves; then the
    /// health check fails and the listener drains as edgefront-core's
    /// does.
    pub async fn serve(
        self: Arc<Self>,
        listener: TcpListener,
        tls: Option<Arc<Acceptor>>,
        limits: ServerLimits,
        shutdown: impl Future<Output = ()>,
    ) -> ServeReport {
        let this = self.clone();
        let shutdown = async move {
            shutdown.await;
            this.draining.store(true, Ordering::Relaxed);
        };
        match tls {
            None => serve(listener, self, limits, shutdown).await,
            Some(acceptor) => {
                self.count_handshakes(&acceptor);
                serve_tls(listener, acceptor, self, limits, shutdown).await
            }
        }
    }

    /// Counts `acceptor`'s handshakes into the registry, unless it already
    /// reports them elsewhere.
    fn count_handshakes(&self, acceptor: &Acceptor) {
        let results = HandshakeResult::ALL.map(|r| {
            self.registry.counter(
                HANDSHAKES,
                &labels(&[("result", r.as_str())]),
                "TLS handshakes on the decision listener by result.",
            )
        });
        let duration = self.registry.histogram(
            HANDSHAKE_DURATION,
            "",
            "Duration of completed and failed TLS handshakes on the decision listener, in seconds.",
        );
        acceptor.set_on_handshake(Arc::new(move |r: HandshakeResult, d: Duration| {
            if let Some(i) = HandshakeResult::ALL.iter().position(|x| *x == r) {
                results[i].inc();
            }
            duration.observe(d);
        }));
    }

    /// Answers one request, as the listener hands it over.
    pub async fn handle<B>(&self, req: Request<B>) -> Response<Body>
    where
        B: hyper::body::Body<Data = Bytes> + Send,
        B::Error: Into<BoxError>,
    {
        let path = req.uri().path();
        if path == HEALTH_PATH && matches!(*req.method(), Method::GET | Method::HEAD) {
            return if self.draining() {
                text(StatusCode::SERVICE_UNAVAILABLE, "draining")
            } else {
                text(StatusCode::OK, "OK")
            };
        }
        if path == METRICS_PATH && matches!(*req.method(), Method::GET | Method::HEAD) {
            let mut r = Response::new(full(self.registry.render()));
            r.headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(CONTENT_TYPE));
            return r;
        }
        let Some(mounted) = self
            .frontends
            .iter()
            .find(|m| path.starts_with(m.frontend.path_prefix()))
        else {
            return if is_grpc(&req) {
                Status::unimplemented(format!("no decision service at {path}")).into_http()
            } else {
                text(StatusCode::NOT_FOUND, "not found")
            };
        };
        let protocol = mounted.frontend.protocol();
        let refuse = |r: Refusal| {
            mounted.count(r.outcome());
            r.response(protocol)
        };
        if !self.client_allowed(&req) {
            return refuse(Refusal::Denied);
        }
        let deadline = req
            .headers()
            .get("grpc-timeout")
            .and_then(|v| v.to_str().ok())
            .and_then(grpc_timeout);
        let (parts, body) = req.into_parts();
        let limited = Limited::new(body, self.options.max_request_bytes);
        let body = match self
            .bodies
            .within(self.options.body_timeout, limited.collect())
            .await
        {
            Some(Ok(collected)) => collected.to_bytes(),
            Some(Err(e)) if e.is::<http_body_util::LengthLimitError>() => {
                return refuse(Refusal::TooLarge);
            }
            Some(Err(_)) => return refuse(Refusal::BodyAborted),
            None => return refuse(Refusal::BodyTimeout),
        };
        let start = Instant::now();
        let Some(permit) = self.gate.admit(deadline).await else {
            return refuse(Refusal::Overloaded);
        };
        let req = Request::from_parts(parts, body);
        let answer = match mounted.frontend.answer_now(&req) {
            Some(answer) => answer,
            None => mounted.frontend.call(req).await,
        };
        drop(permit);
        mounted.duration.observe(start.elapsed());
        mounted.count(answer.outcome);
        answer.response
    }

    /// Whether the request's TLS client, if any, carries the required name.
    fn client_allowed<B>(&self, req: &Request<B>) -> bool {
        let Some(san) = &self.options.client_san else {
            return true;
        };
        let Some(info) = req.extensions().get::<Arc<TlsInfo>>() else {
            return true;
        };
        info.client
            .as_ref()
            .is_some_and(|c| c.dns_names.iter().chain(&c.uris).any(|n| n == san))
    }
}

impl Handler for DecisionServer {
    type Body = Body;

    async fn call(self: Arc<Self>, req: Request<Incoming>, _: SocketAddr) -> Response<Body> {
        self.handle(req).await
    }

    fn admit_connection(&self, _: SocketAddr) -> bool {
        self.connections.inc();
        true
    }
}

/// A body of `bytes`, for front ends answering with one.
pub fn full(bytes: impl Into<Bytes>) -> Body {
    let bytes = bytes.into();
    Body(BodyKind::Bytes((!bytes.is_empty()).then_some(bytes)))
}

#[cfg(test)]
mod tests;
