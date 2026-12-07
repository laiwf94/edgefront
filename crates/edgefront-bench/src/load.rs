//! The open-loop load generator.
//!
//! A load generator that waits for each response before sending the next
//! request measures the server at whatever rate the server allows: when the
//! server stalls, the generator stalls with it, the requests it would have
//! sent are never sent, and the stall shows up as one slow sample instead
//! of the many a real client population would have seen. That is
//! coordinated omission.
//!
//! This one sends on a fixed schedule instead. A [`Schedule`] is a list of
//! [`Phase`]s, each a constant arrival rate held for a duration (a stepped
//! schedule is several phases), and request `k` of a phase is due exactly
//! `k / rate` seconds after the phase starts, whatever happened to earlier
//! requests. A dispatcher hands each request to the connection workers at
//! its due time; a request that finds every connection busy waits in a
//! queue, and its latency is measured from the time it was due (its
//! *response time*), so the wait counts. The time from the moment it was
//! written to the connection is recorded too (its *service time*): the two
//! differ exactly by the queueing a closed-loop tool would have hidden.
//!
//! Over HTTP/1.1 each of `connections` workers owns one connection and
//! sends one request at a time on it. Over HTTP/2 each worker owns one
//! connection and multiplexes every request it takes as a stream of its
//! own, up to the server's concurrent stream limit. A connection that fails
//! is replaced on the next request.
//!
//! A request whose response has not fully arrived `timeout` after it was
//! due is counted as a timeout and kept out of the histograms, as is any
//! other failure; [`Errors`] counts them by kind. With
//! [`LoadConfig::grpc`] every request is a gRPC call, and one whose answer
//! is not HTTP 200 with `grpc-status: 0` (in the trailers, or the headers
//! of a Trailers-Only answer) is a gRPC error.
//!
//! **Closed-loop streams.** With [`LoadConfig::streams`] the schedule's
//! rates are ignored and each phase instead keeps that many requests on
//! the wire for its duration: every stream sends its next request as soon
//! as the last one is answered (or fails), over HTTP/2 connections it
//! shares with the other streams (stream `i` on connection
//! `i % connections`). That is the most the target answers at that
//! concurrency, which a fixed schedule can only bracket. Coordinated
//! omission does not arise in the sense above: there is no schedule to
//! fall behind, so a request's response time is from the moment its
//! stream sent it, and [`PhaseReport::scheduled`] counts the requests
//! each phase sent. A request belongs to the phase it was sent in. The
//! streams run on up to [`LoadConfig::threads`] threads (by default the
//! CPUs the process may use), each a single-threaded runtime owning its
//! share of the connections and their streams, so the load grows with
//! the CPUs it is given.
//!
//! Each phase also reports the most requests that were on the wire at once
//! while it ran ([`PhaseReport::peak_in_flight`]): over HTTP/2, the most
//! concurrent streams.

use std::fmt;
use std::future::Future;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use bytes::Bytes;
use http::uri::{Authority, PathAndQuery, Scheme};
use http::{HeaderValue, Request, Response, Uri, Version, header};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::client::conn::{http1, http2};
use hyper_util::rt::{TokioExecutor, TokioIo};
use tokio::net::TcpStream;
use tokio::sync::{Mutex, mpsc};
use tokio::time::{Instant, sleep_until, timeout_at};

use crate::histogram::Histogram;
use crate::tls::TlsClient;

/// The HTTP version the generator speaks, over cleartext TCP.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// HTTP/1.1, one request at a time per connection.
    Http1,
    /// HTTP/2 with prior knowledge, many streams per connection.
    Http2,
}

/// A constant arrival rate held for a duration.
#[derive(Clone, Debug, PartialEq)]
pub struct Phase {
    /// The phase's name in reports.
    pub name: String,
    /// Requests per second; 0 is a pause.
    pub rate: f64,
    /// How long the phase lasts.
    pub duration: Duration,
    /// Whether the phase is warm-up, left out of [`RunReport::measured`].
    pub warmup: bool,
}

impl Phase {
    /// A measured phase.
    pub fn new(name: impl Into<String>, rate: f64, duration: Duration) -> Self {
        Phase {
            name: name.into(),
            rate,
            duration,
            warmup: false,
        }
    }

    /// The same phase, marked as warm-up.
    pub fn warmup(self) -> Self {
        Phase {
            warmup: true,
            ..self
        }
    }

    /// How many requests the phase sends: one every `1 / rate` seconds
    /// from its start, the first at its start, none at its end.
    pub fn requests(&self) -> u64 {
        let exact = self.rate * self.duration.as_secs_f64();
        // Up to the last request due strictly before the end, tolerating
        // the rounding in rate × duration.
        let whole = exact.round();
        if (exact - whole).abs() < 1e-9 {
            whole as u64
        } else {
            exact.ceil() as u64
        }
    }

    /// When request `k` is due, from the start of the phase.
    fn offset(&self, k: u64) -> Duration {
        Duration::from_secs_f64(k as f64 / self.rate)
    }
}

/// The phases of a run, back to back.
#[derive(Clone, Debug, PartialEq)]
pub struct Schedule {
    phases: Vec<Phase>,
}

impl Schedule {
    /// Any list of phases.
    pub fn new(phases: Vec<Phase>) -> Self {
        Schedule { phases }
    }

    /// One phase at a constant rate.
    pub fn constant(rate: f64, duration: Duration) -> Self {
        Schedule::new(vec![Phase::new("constant", rate, duration)])
    }

    /// `steps` phases of `step_duration` each, the first at `start` requests
    /// per second and each later one `step` higher, named `step-1` onward.
    pub fn stepped(start: f64, step: f64, steps: usize, step_duration: Duration) -> Self {
        Schedule::new(
            (0..steps)
                .map(|i| {
                    Phase::new(
                        format!("step-{}", i + 1),
                        start + step * i as f64,
                        step_duration,
                    )
                })
                .collect(),
        )
    }

    /// The same schedule after a warm-up phase.
    pub fn with_warmup(mut self, rate: f64, duration: Duration) -> Self {
        self.phases
            .insert(0, Phase::new("warmup", rate, duration).warmup());
        self
    }

    /// The phases in order.
    pub fn phases(&self) -> &[Phase] {
        &self.phases
    }

    /// The sum of the phases' durations.
    pub fn duration(&self) -> Duration {
        self.phases.iter().map(|p| p.duration).sum()
    }
}

/// Builds the request with a sequence number: 0 for the first request of
/// the run, counting across phases. Only the method, path and query,
/// headers and body are used; the generator sets the version, authority
/// and (over HTTP/1.1) the `Host` header unless the request has one.
pub trait RequestSource: Send + Sync + 'static {
    /// The request numbered `seq`.
    fn request(&self, seq: u64) -> Request<Full<Bytes>>;
}

impl<F> RequestSource for F
where
    F: Fn(u64) -> Request<Full<Bytes>> + Send + Sync + 'static,
{
    fn request(&self, seq: u64) -> Request<Full<Bytes>> {
        self(seq)
    }
}

/// A `GET` of one path, the same for every request.
#[derive(Clone, Debug)]
pub struct Get(pub String);

impl RequestSource for Get {
    fn request(&self, _seq: u64) -> Request<Full<Bytes>> {
        let mut request = Request::new(Full::new(Bytes::new()));
        if let Ok(uri) = self.0.parse() {
            *request.uri_mut() = uri;
        }
        request
    }
}

/// What to load, how and how hard.
#[derive(Clone, Debug)]
pub struct LoadConfig {
    /// The address to connect to.
    pub addr: SocketAddr,
    /// The `Host` header or `:authority`; [`LoadConfig::new`] uses the
    /// address.
    pub authority: String,
    /// The HTTP version.
    pub protocol: Protocol,
    /// How many connections to open (one worker each).
    pub connections: usize,
    /// How long after its due time a request may take before it counts
    /// as a timeout.
    pub timeout: Duration,
    /// The arrival schedule.
    pub schedule: Schedule,
    /// Speak TLS to the target, with this client; `None` is cleartext.
    pub tls: Option<TlsClient>,
    /// Hold every answer to gRPC's rules: HTTP 200 and `grpc-status: 0`.
    pub grpc: bool,
    /// Keep this many requests on the wire in every phase instead of
    /// sending on the schedule (HTTP/2 only); see the module docs.
    pub streams: Option<usize>,
    /// The most threads closed-loop streams run on, each with its own
    /// connections and streams; [`LoadConfig::new`] takes the CPUs this
    /// process may run on. The schedule ignores it.
    pub threads: usize,
}

impl LoadConfig {
    /// Eight connections, a ten-second timeout and the address as the
    /// authority.
    pub fn new(addr: SocketAddr, protocol: Protocol, schedule: Schedule) -> Self {
        LoadConfig {
            addr,
            authority: addr.to_string(),
            protocol,
            connections: 8,
            timeout: Duration::from_secs(10),
            schedule,
            tls: None,
            grpc: false,
            streams: None,
            threads: available_cpus(),
        }
    }
}

/// The CPUs this process may run on: its affinity mask and its cgroup's
/// CPU quota, so a container pinned to two CPUs gets two.
pub fn available_cpus() -> usize {
    std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
}

/// Why a run could not start.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadError {
    /// The schedule has no phases.
    NoPhases,
    /// A phase's rate is negative, infinite or not a number.
    InvalidRate {
        /// The phase's name.
        phase: String,
    },
    /// `connections` is zero.
    NoConnections,
    /// `timeout` is zero.
    ZeroTimeout,
    /// `authority` is not a valid authority.
    InvalidAuthority(String),
    /// `streams` is zero.
    NoStreams,
    /// Closed-loop streams over HTTP/1.1.
    StreamsNeedHttp2,
    /// `threads` is zero.
    NoThreads,
    /// A thread for closed-loop streams, or its runtime, could not start.
    Thread(String),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::NoPhases => write!(f, "the schedule has no phases"),
            LoadError::InvalidRate { phase } => {
                write!(f, "phase {phase:?} needs a finite rate of 0 or more")
            }
            LoadError::NoConnections => write!(f, "at least one connection is needed"),
            LoadError::ZeroTimeout => write!(f, "the timeout must be above zero"),
            LoadError::InvalidAuthority(authority) => {
                write!(f, "{authority:?} is not a valid authority")
            }
            LoadError::NoStreams => write!(f, "a closed-loop load needs at least one stream"),
            LoadError::StreamsNeedHttp2 => {
                write!(f, "closed-loop streams need HTTP/2")
            }
            LoadError::NoThreads => write!(f, "a load needs at least one thread"),
            LoadError::Thread(e) => write!(f, "cannot start a load thread: {e}"),
        }
    }
}

impl std::error::Error for LoadError {}

/// Failed requests by kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Errors {
    /// The TCP connect or the protocol handshake failed.
    pub connect: u64,
    /// No complete response within the timeout of the due time.
    pub timeout: u64,
    /// The connection failed while sending or reading.
    pub other: u64,
    /// A gRPC call answered without HTTP 200 and `grpc-status: 0`.
    pub grpc: u64,
}

impl Errors {
    /// Every failed request.
    pub fn total(&self) -> u64 {
        self.connect + self.timeout + self.other + self.grpc
    }

    fn add(&mut self, other: &Errors) {
        self.connect += other.connect;
        self.timeout += other.timeout;
        self.other += other.other;
        self.grpc += other.grpc;
    }
}

/// What one phase saw.
#[derive(Clone, Debug)]
pub struct PhaseReport {
    /// The phase's name.
    pub name: String,
    /// The scheduled rate, requests per second.
    pub rate: f64,
    /// The phase's duration.
    pub duration: Duration,
    /// Whether it was warm-up.
    pub warmup: bool,
    /// Requests the schedule sent.
    pub scheduled: u64,
    /// Requests answered with a complete response.
    pub completed: u64,
    /// Completed responses by status class: 1xx to 5xx.
    pub status_classes: [u64; 5],
    /// Requests that failed.
    pub errors: Errors,
    /// Response body bytes received.
    pub body_bytes: u64,
    /// Nanoseconds from each request's due time to the end of its
    /// response: the latency corrected for coordinated omission.
    pub response_time: Histogram,
    /// Nanoseconds from the moment each request was written to the end of
    /// its response, the latency a closed-loop tool reports.
    pub service_time: Histogram,
    /// The most requests written and not yet answered at once, counted
    /// when one of this phase's requests was written.
    pub peak_in_flight: u64,
}

impl PhaseReport {
    fn new(phase: &Phase) -> Self {
        PhaseReport {
            name: phase.name.clone(),
            rate: phase.rate,
            duration: phase.duration,
            warmup: phase.warmup,
            scheduled: phase.requests(),
            completed: 0,
            status_classes: [0; 5],
            errors: Errors::default(),
            body_bytes: 0,
            response_time: Histogram::default(),
            service_time: Histogram::default(),
            peak_in_flight: 0,
        }
    }

    /// Completed responses per second of the phase.
    pub fn throughput(&self) -> f64 {
        let secs = self.duration.as_secs_f64();
        if secs > 0.0 {
            self.completed as f64 / secs
        } else {
            0.0
        }
    }

    fn record(&mut self, outcome: Outcome) {
        match outcome.result {
            Ok(Answer {
                status,
                body_bytes,
                sent,
            }) => {
                self.completed += 1;
                let class = (status / 100).clamp(1, 5) as usize - 1;
                self.status_classes[class] += 1;
                self.body_bytes += body_bytes;
                self.response_time
                    .record_duration(outcome.done - outcome.due);
                self.service_time.record_duration(outcome.done - sent);
            }
            Err(Failure::Connect) => self.errors.connect += 1,
            Err(Failure::Timeout) => self.errors.timeout += 1,
            Err(Failure::Other) => self.errors.other += 1,
            Err(Failure::Grpc) => self.errors.grpc += 1,
        }
    }

    /// Adds `other`, a later phase, to this one.
    fn absorb(&mut self, other: &PhaseReport) {
        self.duration += other.duration;
        self.combine(other);
    }

    /// Adds what `other` saw over the same time: the same phase, from
    /// another thread's streams.
    fn combine(&mut self, other: &PhaseReport) {
        self.scheduled += other.scheduled;
        self.completed += other.completed;
        for (mine, theirs) in self.status_classes.iter_mut().zip(other.status_classes) {
            *mine += theirs;
        }
        self.errors.add(&other.errors);
        self.body_bytes += other.body_bytes;
        self.response_time.merge(&other.response_time);
        self.service_time.merge(&other.service_time);
        self.peak_in_flight = self.peak_in_flight.max(other.peak_in_flight);
    }
}

/// What a run saw, phase by phase.
#[derive(Clone, Debug)]
pub struct RunReport {
    /// The HTTP version used.
    pub protocol: Protocol,
    /// The connections opened.
    pub connections: usize,
    /// One report per phase of the schedule, in order.
    pub phases: Vec<PhaseReport>,
    /// From the start of the first phase to the last response.
    pub elapsed: Duration,
}

impl RunReport {
    /// Every phase but warm-up merged into one, named `measured`, with
    /// the mean scheduled rate over the measured time.
    pub fn measured(&self) -> PhaseReport {
        let mut total = PhaseReport::new(&Phase::new("measured", 0.0, Duration::ZERO));
        for phase in self.phases.iter().filter(|p| !p.warmup) {
            total.absorb(phase);
        }
        let secs = total.duration.as_secs_f64();
        if secs > 0.0 {
            total.rate = total.scheduled as f64 / secs;
        }
        total
    }
}

/// Runs the schedule against the target and reports what each phase saw.
/// It returns once every request has been answered, has failed or has
/// timed out.
pub async fn run(
    config: LoadConfig,
    source: Arc<dyn RequestSource>,
) -> Result<RunReport, LoadError> {
    let target = Target::new(&config, source)?;
    if let Some(streams) = config.streams {
        return closed(target, config, streams).await;
    }
    let in_flight = Arc::new(InFlight::new(config.schedule.phases.len()));
    let (job_tx, job_rx) = mpsc::unbounded_channel();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel();
    let jobs = Arc::new(Mutex::new(job_rx));
    for _ in 0..config.connections {
        tokio::spawn(worker(
            Arc::clone(&target),
            Arc::clone(&jobs),
            out_tx.clone(),
            Arc::clone(&in_flight),
        ));
    }
    drop(out_tx);

    let mut phases: Vec<PhaseReport> = config
        .schedule
        .phases
        .iter()
        .map(PhaseReport::new)
        .collect();
    let start = Instant::now();
    tokio::spawn(dispatch(config.schedule.phases, start, job_tx));
    while let Some(outcome) = out_rx.recv().await {
        let phase = outcome.phase;
        phases[phase].record(outcome);
    }
    for (report, peak) in phases.iter_mut().zip(&in_flight.peaks) {
        report.peak_in_flight = peak.load(Ordering::Relaxed);
    }
    Ok(RunReport {
        protocol: config.protocol,
        connections: config.connections,
        phases,
        elapsed: start.elapsed(),
    })
}

/// Runs `config`'s phases with `streams` requests on the wire in each, over
/// `config.connections` shared HTTP/2 connections.
///
/// The streams and connections are split between up to `config.threads`
/// threads, each with a single-threaded runtime of its own: connection `c`
/// belongs to thread `c % threads`, and stream `i`, on connection
/// `i % connections`, runs on that connection's thread. A stream, its
/// connection's task and the reports it writes then share one thread, so
/// an answer wakes nothing on another CPU and no lock is contended: the
/// load scales with the CPUs it is given, where tasks moved between the
/// threads of one runtime made a second CPU slower than one. With one
/// thread the streams run on the caller's runtime.
async fn closed(
    target: Arc<Target>,
    config: LoadConfig,
    streams: usize,
) -> Result<RunReport, LoadError> {
    let phases = config.schedule.phases;
    let threads = config.threads.min(config.connections).min(streams);
    let in_flight = Arc::new(InFlight::new(phases.len()));
    let start = Instant::now();
    let mut ends = Vec::with_capacity(phases.len());
    let mut end = start;
    for phase in &phases {
        end += phase.duration;
        ends.push(end);
    }
    let ends = Arc::new(ends);
    let mut empty: Vec<PhaseReport> = phases.iter().map(PhaseReport::new).collect();
    for report in &mut empty {
        report.scheduled = 0;
    }
    let shards = Shard::split(config.connections, streams, threads);
    let mut reports = empty.clone();
    if let [shard] = shards.as_slice() {
        let shard = shard.clone();
        let seen = shard
            .run(target, Arc::clone(&ends), Arc::clone(&in_flight), empty)
            .await;
        for (report, seen) in reports.iter_mut().zip(&seen) {
            report.combine(seen);
        }
    } else {
        let mut results = Vec::with_capacity(shards.len());
        for (index, shard) in shards.into_iter().enumerate() {
            let (tx, rx) = tokio::sync::oneshot::channel();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| LoadError::Thread(e.to_string()))?;
            let (target, ends, in_flight, empty) = (
                Arc::clone(&target),
                Arc::clone(&ends),
                Arc::clone(&in_flight),
                empty.clone(),
            );
            std::thread::Builder::new()
                .name(format!("load-{index}"))
                .spawn(move || {
                    let seen = runtime.block_on(shard.run(target, ends, in_flight, empty));
                    let _ = tx.send(seen);
                })
                .map_err(|e| LoadError::Thread(e.to_string()))?;
            results.push(rx);
        }
        for rx in results {
            let seen = rx
                .await
                .map_err(|_| LoadError::Thread("a load thread stopped early".into()))?;
            for (report, seen) in reports.iter_mut().zip(&seen) {
                report.combine(seen);
            }
        }
    }
    for (report, peak) in reports.iter_mut().zip(&in_flight.peaks) {
        report.peak_in_flight = peak.load(Ordering::Relaxed);
    }
    Ok(RunReport {
        protocol: config.protocol,
        connections: config.connections,
        phases: reports,
        elapsed: start.elapsed(),
    })
}

/// One thread's share of a closed-loop load.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Shard {
    /// Its connections.
    connections: usize,
    /// Each of its streams' connection, an index into its own.
    streams: Vec<usize>,
    /// Its first request's sequence number.
    first_seq: u64,
    /// The step between its sequence numbers: the number of shards, so
    /// that together they number the requests 0, 1, 2 and on.
    stride: u64,
}

impl Shard {
    /// Splits `connections` and `streams` between `threads` shards, stream
    /// `i` on connection `i % connections` and connection `c` in shard
    /// `c % threads`.
    fn split(connections: usize, streams: usize, threads: usize) -> Vec<Shard> {
        let threads = threads.clamp(1, connections.max(1));
        let mut shards: Vec<Shard> = (0..threads)
            .map(|t| Shard {
                connections: (connections - t).div_ceil(threads),
                streams: Vec::new(),
                first_seq: t as u64,
                stride: threads as u64,
            })
            .collect();
        for stream in 0..streams {
            let conn = stream % connections;
            shards[conn % threads].streams.push(conn / threads);
        }
        shards.retain(|s| !s.streams.is_empty());
        let stride = shards.len() as u64;
        for (index, shard) in shards.iter_mut().enumerate() {
            shard.first_seq = index as u64;
            shard.stride = stride;
        }
        shards
    }

    /// Runs the shard's streams on the current runtime until the last
    /// phase ends, and returns what they saw, phase by phase, written
    /// into `reports`.
    async fn run(
        self,
        target: Arc<Target>,
        ends: Arc<Vec<Instant>>,
        in_flight: Arc<InFlight>,
        reports: Vec<PhaseReport>,
    ) -> Vec<PhaseReport> {
        let slots: Arc<Vec<Mutex<Option<Conn>>>> =
            Arc::new((0..self.connections).map(|_| Mutex::new(None)).collect());
        let shared = Arc::new(ShardState {
            seq: AtomicU64::new(0),
            first_seq: self.first_seq,
            stride: self.stride,
            reports: StdMutex::new(reports),
        });
        let mut tasks = tokio::task::JoinSet::new();
        for slot in self.streams {
            tasks.spawn(closed_stream(
                Arc::clone(&target),
                Arc::clone(&slots),
                slot,
                Arc::clone(&shared),
                Arc::clone(&ends),
                Arc::clone(&in_flight),
            ));
        }
        while tasks.join_next().await.is_some() {}
        // The streams have ended; their connections' tasks end with the
        // senders dropped here.
        drop(slots);
        let reports = &shared.reports;
        std::mem::take(&mut *reports.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// What a shard's streams share: their sequence numbers and reports.
struct ShardState {
    seq: AtomicU64,
    first_seq: u64,
    stride: u64,
    reports: StdMutex<Vec<PhaseReport>>,
}

impl ShardState {
    /// The next request's sequence number.
    fn next_seq(&self) -> u64 {
        self.first_seq + self.seq.fetch_add(1, Ordering::Relaxed) * self.stride
    }

    fn record(&self, outcome: Outcome) {
        let mut reports = self.reports.lock().unwrap_or_else(|e| e.into_inner());
        let report = &mut reports[outcome.phase];
        report.scheduled += 1;
        report.record(outcome);
    }
}

/// How long a stream waits after a failed connect before it tries again,
/// so a target that is down is not asked thousands of times a second.
const RECONNECT_PAUSE: Duration = Duration::from_millis(10);

/// One closed-loop stream: sends a request, waits for its answer and
/// sends the next, until the last phase ends.
async fn closed_stream(
    target: Arc<Target>,
    slots: Arc<Vec<Mutex<Option<Conn>>>>,
    slot: usize,
    shard: Arc<ShardState>,
    ends: Arc<Vec<Instant>>,
    in_flight: Arc<InFlight>,
) {
    loop {
        let due = Instant::now();
        let Some(phase) = ends.iter().position(|&end| due < end) else {
            return;
        };
        let request = target.request(shard.next_seq());
        let deadline = due + target.timeout;
        let sender = {
            let mut conn = slots[slot].lock().await;
            match ready(&target, &mut conn, deadline).await {
                Ok(()) => match conn.as_ref() {
                    Some(Conn::Http2(sender)) => Ok(sender.clone()),
                    // Target::new refuses streams over HTTP/1.1.
                    _ => Err(Failure::Other),
                },
                Err(failure) => Err(failure),
            }
        };
        let result = match sender {
            Err(failure) => Err(failure),
            Ok(mut sender) => match timeout_at(deadline, sender.ready()).await {
                Ok(Ok(())) => {
                    let _guard = in_flight.start(phase);
                    exchange(
                        sender.send_request(request),
                        Instant::now(),
                        deadline,
                        target.grpc,
                    )
                    .await
                }
                Ok(Err(_)) => Err(Failure::Other),
                Err(_) => Err(Failure::Timeout),
            },
        };
        let failed_connect = matches!(result, Err(Failure::Connect));
        shard.record(Outcome {
            phase,
            due,
            done: Instant::now(),
            result,
        });
        if failed_connect {
            tokio::time::sleep(RECONNECT_PAUSE).await;
        }
    }
}

/// Requests on the wire now, and the most there were at once while each
/// phase's requests were being written.
struct InFlight {
    now: AtomicU64,
    peaks: Vec<AtomicU64>,
}

impl InFlight {
    fn new(phases: usize) -> Self {
        InFlight {
            now: AtomicU64::new(0),
            peaks: (0..phases).map(|_| AtomicU64::new(0)).collect(),
        }
    }

    /// One more request of `phase` on the wire, until the guard drops.
    fn start(self: &Arc<Self>, phase: usize) -> InFlightGuard {
        let now = self.now.fetch_add(1, Ordering::Relaxed) + 1;
        self.peaks[phase].fetch_max(now, Ordering::Relaxed);
        InFlightGuard(Arc::clone(self))
    }
}

struct InFlightGuard(Arc<InFlight>);

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        self.0.now.fetch_sub(1, Ordering::Relaxed);
    }
}

/// The validated config every worker shares.
struct Target {
    addr: SocketAddr,
    authority: Authority,
    host: HeaderValue,
    protocol: Protocol,
    timeout: Duration,
    source: Arc<dyn RequestSource>,
    tls: Option<TlsClient>,
    grpc: bool,
}

impl Target {
    fn new(config: &LoadConfig, source: Arc<dyn RequestSource>) -> Result<Arc<Self>, LoadError> {
        if config.schedule.phases.is_empty() {
            return Err(LoadError::NoPhases);
        }
        if let Some(phase) = config
            .schedule
            .phases
            .iter()
            .find(|p| !p.rate.is_finite() || p.rate < 0.0)
        {
            return Err(LoadError::InvalidRate {
                phase: phase.name.clone(),
            });
        }
        if config.connections == 0 {
            return Err(LoadError::NoConnections);
        }
        if config.timeout.is_zero() {
            return Err(LoadError::ZeroTimeout);
        }
        if config.threads == 0 {
            return Err(LoadError::NoThreads);
        }
        match config.streams {
            Some(0) => return Err(LoadError::NoStreams),
            Some(_) if config.protocol != Protocol::Http2 => {
                return Err(LoadError::StreamsNeedHttp2);
            }
            _ => {}
        }
        let invalid = || LoadError::InvalidAuthority(config.authority.clone());
        let authority: Authority = config.authority.parse().map_err(|_| invalid())?;
        let host = HeaderValue::from_str(authority.as_str()).map_err(|_| invalid())?;
        Ok(Arc::new(Target {
            addr: config.addr,
            authority,
            host,
            protocol: config.protocol,
            timeout: config.timeout,
            source,
            tls: config.tls.clone(),
            grpc: config.grpc,
        }))
    }

    /// The source's request numbered `seq`, addressed for the protocol.
    fn request(&self, seq: u64) -> Request<Full<Bytes>> {
        let mut request = self.source.request(seq);
        let path = request
            .uri()
            .path_and_query()
            .cloned()
            .unwrap_or_else(|| PathAndQuery::from_static("/"));
        match self.protocol {
            Protocol::Http1 => {
                *request.uri_mut() = Uri::from(path);
                *request.version_mut() = Version::HTTP_11;
                if !request.headers().contains_key(header::HOST) {
                    request
                        .headers_mut()
                        .insert(header::HOST, self.host.clone());
                }
            }
            Protocol::Http2 => {
                let mut parts = http::uri::Parts::default();
                parts.scheme = Some(if self.tls.is_some() {
                    Scheme::HTTPS
                } else {
                    Scheme::HTTP
                });
                parts.authority = Some(self.authority.clone());
                parts.path_and_query = Some(path);
                // Scheme, authority and path are each valid, so the URI is.
                *request.uri_mut() = Uri::from_parts(parts).expect("a valid absolute URI");
                *request.version_mut() = Version::HTTP_2;
                request.headers_mut().remove(header::HOST);
            }
        }
        request
    }

    async fn connect(&self) -> Result<Conn, Failure> {
        let stream = TcpStream::connect(self.addr)
            .await
            .map_err(|_| Failure::Connect)?;
        // Small requests are written whole; Nagle would only delay them.
        let _ = stream.set_nodelay(true);
        match &self.tls {
            None => self.handshake(TokioIo::new(stream)).await,
            Some(tls) => {
                let stream = tls.connect(stream).await.map_err(|_| Failure::Connect)?;
                self.handshake(TokioIo::new(stream)).await
            }
        }
    }

    async fn handshake<I>(&self, io: I) -> Result<Conn, Failure>
    where
        I: hyper::rt::Read + hyper::rt::Write + Unpin + Send + 'static,
    {
        match self.protocol {
            Protocol::Http1 => {
                let (sender, connection) =
                    http1::handshake(io).await.map_err(|_| Failure::Connect)?;
                tokio::spawn(connection);
                Ok(Conn::Http1(sender))
            }
            Protocol::Http2 => {
                let (sender, connection) = http2::handshake(TokioExecutor::new(), io)
                    .await
                    .map_err(|_| Failure::Connect)?;
                tokio::spawn(connection);
                Ok(Conn::Http2(sender))
            }
        }
    }
}

enum Conn {
    Http1(http1::SendRequest<Full<Bytes>>),
    Http2(http2::SendRequest<Full<Bytes>>),
}

impl Conn {
    fn is_closed(&self) -> bool {
        match self {
            Conn::Http1(sender) => sender.is_closed(),
            Conn::Http2(sender) => sender.is_closed(),
        }
    }
}

/// A request due at a moment.
struct Job {
    seq: u64,
    phase: usize,
    due: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    Connect,
    Timeout,
    Other,
    Grpc,
}

struct Answer {
    status: u16,
    body_bytes: u64,
    sent: Instant,
}

struct Outcome {
    phase: usize,
    due: Instant,
    done: Instant,
    result: Result<Answer, Failure>,
}

/// How close to a due time the dispatcher stops sleeping and spins.
/// tokio's timer fires up to a millisecond late, which would show up in
/// every response time; yielding through the last stretch instead puts
/// each request on the wire within microseconds of its due time, and lets
/// the dispatcher's thread run the worker it just woke.
const SPIN: Duration = Duration::from_millis(2);

/// Waits until `due`: a timer sleep, then yields for the last [`SPIN`].
async fn wait_until(due: Instant) {
    loop {
        let now = Instant::now();
        if now >= due {
            return;
        }
        if due - now > SPIN {
            sleep_until(due - SPIN).await;
        } else {
            tokio::task::yield_now().await;
        }
    }
}

/// Hands each request to the workers at its due time, then closes the
/// queue.
async fn dispatch(phases: Vec<Phase>, start: Instant, jobs: mpsc::UnboundedSender<Job>) {
    let mut phase_start = start;
    let mut seq = 0;
    for (index, phase) in phases.iter().enumerate() {
        for k in 0..phase.requests() {
            let due = phase_start + phase.offset(k);
            wait_until(due).await;
            if jobs
                .send(Job {
                    seq,
                    phase: index,
                    due,
                })
                .is_err()
            {
                return;
            }
            seq += 1;
        }
        phase_start += phase.duration;
    }
}

/// Owns one connection and serves queued requests on it until the queue
/// closes.
async fn worker(
    target: Arc<Target>,
    jobs: Arc<Mutex<mpsc::UnboundedReceiver<Job>>>,
    out: mpsc::UnboundedSender<Outcome>,
    in_flight: Arc<InFlight>,
) {
    let mut conn: Option<Conn> = None;
    loop {
        let Some(job) = jobs.lock().await.recv().await else {
            return;
        };
        let deadline = job.due + target.timeout;
        let report = |result| {
            let _ = out.send(Outcome {
                phase: job.phase,
                due: job.due,
                done: Instant::now(),
                result,
            });
        };
        if Instant::now() >= deadline {
            // It waited out its whole timeout in the queue.
            report(Err(Failure::Timeout));
            continue;
        }
        match ready(&target, &mut conn, deadline).await {
            Err(failure) => report(Err(failure)),
            Ok(()) => match conn.as_mut() {
                Some(Conn::Http1(sender)) => {
                    let sent = Instant::now();
                    let guard = in_flight.start(job.phase);
                    let result = exchange(
                        sender.send_request(target.request(job.seq)),
                        sent,
                        deadline,
                        target.grpc,
                    )
                    .await;
                    drop(guard);
                    if result.is_err() {
                        // A response may still be on its way; never read it
                        // as the next request's.
                        conn = None;
                    }
                    report(result);
                }
                Some(Conn::Http2(sender)) => {
                    let mut sender = sender.clone();
                    let request = target.request(job.seq);
                    let out = out.clone();
                    let in_flight = Arc::clone(&in_flight);
                    let grpc = target.grpc;
                    tokio::spawn(async move {
                        let result = match timeout_at(deadline, sender.ready()).await {
                            Ok(Ok(())) => {
                                let _guard = in_flight.start(job.phase);
                                exchange(
                                    sender.send_request(request),
                                    Instant::now(),
                                    deadline,
                                    grpc,
                                )
                                .await
                            }
                            Ok(Err(_)) => Err(Failure::Other),
                            Err(_) => Err(Failure::Timeout),
                        };
                        let _ = out.send(Outcome {
                            phase: job.phase,
                            due: job.due,
                            done: Instant::now(),
                            result,
                        });
                    });
                }
                // `ready` leaves a connection in place when it succeeds.
                None => unreachable!("ready returned without a connection"),
            },
        }
    }
}

/// Makes sure `conn` holds a connection that can take a request now,
/// opening a new one when there is none or the old one has closed.
async fn ready(target: &Target, conn: &mut Option<Conn>, deadline: Instant) -> Result<(), Failure> {
    // An HTTP/1.1 connection the server has just closed can look open
    // until it is asked; one fresh connection gets a second chance.
    for _ in 0..2 {
        if conn.as_ref().is_none_or(Conn::is_closed) {
            *conn = None;
            *conn = Some(
                timeout_at(deadline, target.connect())
                    .await
                    .map_err(|_| Failure::Timeout)??,
            );
        }
        match conn.as_mut() {
            Some(Conn::Http1(sender)) => match timeout_at(deadline, sender.ready()).await {
                Ok(Ok(())) => return Ok(()),
                Ok(Err(_)) => *conn = None,
                Err(_) => return Err(Failure::Timeout),
            },
            // HTTP/2 waits for stream capacity per request instead.
            _ => return Ok(()),
        }
    }
    Err(Failure::Other)
}

/// Waits for the response and reads its body to the end, by the deadline.
/// With `grpc`, an answer without HTTP 200 and `grpc-status: 0` fails.
async fn exchange<F>(
    response: F,
    sent: Instant,
    deadline: Instant,
    grpc: bool,
) -> Result<Answer, Failure>
where
    F: Future<Output = hyper::Result<Response<Incoming>>>,
{
    let read = async {
        let response = response.await?;
        let status = response.status().as_u16();
        let mut grpc_status = response.headers().get("grpc-status").cloned();
        let mut body = response.into_body();
        let mut body_bytes = 0u64;
        while let Some(frame) = body.frame().await {
            let frame = frame?;
            if let Some(data) = frame.data_ref() {
                body_bytes += data.len() as u64;
            } else if let Some(trailers) = frame.trailers_ref()
                && let Some(value) = trailers.get("grpc-status")
            {
                grpc_status = Some(value.clone());
            }
        }
        Ok::<_, hyper::Error>((
            Answer {
                status,
                body_bytes,
                sent,
            },
            grpc_status,
        ))
    };
    match timeout_at(deadline, read).await {
        Ok(Ok((answer, grpc_status))) => {
            if grpc && (answer.status != 200 || grpc_status.as_ref().is_none_or(|v| v != "0")) {
                Err(Failure::Grpc)
            } else {
                Ok(answer)
            }
        }
        Ok(Err(_)) => Err(Failure::Other),
        Err(_) => Err(Failure::Timeout),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::convert::Infallible;
    use std::sync::atomic::{AtomicU64, Ordering};

    use hyper::service::service_fn;
    use tokio::net::TcpListener;

    /// What the test server does and has seen.
    #[derive(Default)]
    struct ServerState {
        requests: AtomicU64,
        http2: AtomicU64,
        connections: AtomicU64,
        /// Every request that arrives before this waits for it.
        stall_until: StdMutex<Option<Instant>>,
    }

    impl ServerState {
        fn stall(&self, length: Duration) {
            *self.stall_until.lock().unwrap() = Some(Instant::now() + length);
        }
    }

    /// Serves `/` with a 64-byte body, `/status/N` with status N and
    /// `/sleep/MS` after MS milliseconds, until the test ends. `keep_alive` false closes each
    /// HTTP/1.1 connection after one response.
    async fn server(protocol: Protocol, keep_alive: bool) -> (SocketAddr, Arc<ServerState>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(ServerState::default());
        let shared = Arc::clone(&state);
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                shared.connections.fetch_add(1, Ordering::Relaxed);
                let state = Arc::clone(&shared);
                let service = service_fn(move |request: Request<Incoming>| {
                    let state = Arc::clone(&state);
                    async move {
                        state.requests.fetch_add(1, Ordering::Relaxed);
                        if request.version() == Version::HTTP_2 {
                            state.http2.fetch_add(1, Ordering::Relaxed);
                        }
                        let until = *state.stall_until.lock().unwrap();
                        if let Some(until) = until {
                            sleep_until(until).await;
                        }
                        let path = request.uri().path().to_owned();
                        let mut response =
                            Response::new(Full::new(Bytes::from_static(&[b'x'; 64])));
                        if let Some(code) = path.strip_prefix("/status/") {
                            *response.status_mut() =
                                code.parse::<u16>().unwrap().try_into().unwrap();
                        } else if let Some(ms) = path.strip_prefix("/sleep/") {
                            tokio::time::sleep(Duration::from_millis(ms.parse().unwrap())).await;
                        }
                        Ok::<_, Infallible>(response)
                    }
                });
                let io = TokioIo::new(stream);
                tokio::spawn(async move {
                    match protocol {
                        Protocol::Http1 => {
                            let _ = hyper::server::conn::http1::Builder::new()
                                .keep_alive(keep_alive)
                                .serve_connection(io, service)
                                .await;
                        }
                        Protocol::Http2 => {
                            let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                                .serve_connection(io, service)
                                .await;
                        }
                    }
                });
            }
        });
        (addr, state)
    }

    fn get(path: &str) -> Arc<dyn RequestSource> {
        Arc::new(Get(path.to_owned()))
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn holds_a_constant_rate_over_http1() {
        let (addr, state) = server(Protocol::Http1, true).await;
        let mut config = LoadConfig::new(
            addr,
            Protocol::Http1,
            Schedule::constant(200.0, Duration::from_secs(1)),
        );
        config.connections = 4;
        let report = run(config, get("/")).await.unwrap();
        assert_eq!(report.phases.len(), 1);
        let phase = &report.phases[0];
        assert_eq!(phase.name, "constant");
        assert_eq!(phase.scheduled, 200);
        assert_eq!(phase.completed, 200, "{:?}", phase.errors);
        assert_eq!(phase.errors.total(), 0);
        assert_eq!(phase.status_classes, [0, 200, 0, 0, 0]);
        assert_eq!(phase.body_bytes, 200 * 64);
        assert_eq!(phase.response_time.len(), 200);
        assert_eq!(phase.service_time.len(), 200);
        assert_eq!(phase.throughput(), 200.0);
        // The last request is due at 995 ms: the schedule set the pace.
        assert!(
            report.elapsed >= Duration::from_millis(995),
            "{:?}",
            report.elapsed
        );
        assert_eq!(state.requests.load(Ordering::Relaxed), 200);
        assert!(state.connections.load(Ordering::Relaxed) <= 4);
        assert_eq!(state.http2.load(Ordering::Relaxed), 0);
        assert_eq!(report.protocol, Protocol::Http1);
        assert_eq!(report.connections, 4);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn grpc_calls_count_only_with_status_zero() {
        let origin = crate::origin::Origin::bind("127.0.0.1:0".parse().unwrap())
            .await
            .unwrap();
        // Every third call asks for a path that is not an object (NOT_FOUND
        // in a Trailers-Only answer) and every third a GET with no gRPC
        // status at all; the rest are good calls.
        let source: Arc<dyn RequestSource> = Arc::new(|seq: u64| match seq % 3 {
            0 => crate::origin::grpc_request("/obj/100/k1"),
            1 => crate::origin::grpc_request("/elsewhere"),
            _ => {
                let mut r = Request::new(Full::new(Bytes::new()));
                *r.uri_mut() = Uri::from_static("/obj/100/k2");
                r
            }
        });
        let mut config = LoadConfig::new(
            origin.addr(),
            Protocol::Http2,
            Schedule::constant(300.0, Duration::from_millis(500)),
        );
        config.grpc = true;
        let report = run(config.clone(), Arc::clone(&source)).await.unwrap();
        let m = report.measured();
        assert_eq!(m.scheduled, 150);
        assert_eq!(m.completed, 50);
        assert_eq!(m.errors.grpc, 100);
        assert_eq!(m.errors.total(), 100);
        // Each good answer is one 100-byte message and its 5-byte prefix.
        assert_eq!(m.body_bytes, 50 * 105);
        assert_eq!(m.response_time.len(), 50);

        // Without the gRPC rules every answer is a complete 200.
        config.grpc = false;
        let m = run(config, source).await.unwrap().measured();
        assert_eq!((m.completed, m.errors.total()), (150, 0));
        assert_eq!(m.status_classes[1], 150);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn counts_the_most_streams_in_flight_at_once() {
        // Held 100 ms each at 1,000 a second, about 100 are open at once
        // (Little's law), over two connections.
        let origin = crate::origin::Origin::bind_with_delay(
            "127.0.0.1:0".parse().unwrap(),
            Duration::from_millis(100),
        )
        .await
        .unwrap();
        let schedule = Schedule::constant(1000.0, Duration::from_secs(1))
            .with_warmup(100.0, Duration::from_millis(500));
        let mut config = LoadConfig::new(origin.addr(), Protocol::Http2, schedule);
        config.connections = 2;
        let report = run(config, get("/obj/10/k1")).await.unwrap();
        let measured = report.measured();
        assert_eq!(measured.completed, 1000);
        let warmup = &report.phases[0];
        assert_eq!(warmup.completed, warmup.scheduled);
        // At most what the run's own response times allow, whatever the
        // machine: a request still open when another is written was due
        // less than the slowest response time before that write, and no
        // more than one request is due a millisecond. A slow machine piles
        // requests up and its response times grow to match; a count above
        // this would be the counter's mistake. On an idle machine the
        // slowest answer takes little over 100 ms, so this is about 102.
        let slowest = report
            .phases
            .iter()
            .map(|p| p.response_time.max())
            .max()
            .unwrap();
        let most = slowest / 1_000_000 + 2;
        // At least what Little's law says, less a margin for a slow
        // machine.
        assert!(
            (80..=most).contains(&measured.peak_in_flight),
            "{} with the slowest answer at {slowest} ns",
            measured.peak_in_flight
        );
        // Warm-up: 100 a second held 100 ms is about 10.
        assert!(
            (5..=most).contains(&warmup.peak_in_flight),
            "{} with the slowest answer at {slowest} ns",
            warmup.peak_in_flight
        );

        // Over HTTP/1.1 each connection carries one request at a time.
        let mut config = LoadConfig::new(
            origin.addr(),
            Protocol::Http1,
            Schedule::constant(200.0, Duration::from_millis(500)),
        );
        config.connections = 3;
        let report = run(config, get("/obj/10/k1")).await.unwrap();
        assert_eq!(report.measured().peak_in_flight, 3);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn closed_loop_streams_keep_that_many_on_the_wire() {
        // 8 streams over 2 connections, each answer held 20 ms: a stream
        // finishes at most one request every 20 ms.
        let (addr, state) = server(Protocol::Http2, true).await;
        let schedule = Schedule::constant(1.0, Duration::from_secs(1))
            .with_warmup(1.0, Duration::from_millis(200));
        let mut config = LoadConfig::new(addr, Protocol::Http2, schedule);
        config.connections = 2;
        config.streams = Some(8);
        let report = run(config, get("/sleep/20")).await.unwrap();
        assert_eq!(state.connections.load(Ordering::Relaxed), 2);
        let mut sent = 0;
        for phase in &report.phases {
            // The rates are ignored: each phase counts what it sent.
            assert_eq!(phase.scheduled, phase.completed + phase.errors.total());
            assert_eq!(phase.errors.total(), 0, "{:?}", phase.errors);
            assert!(phase.peak_in_flight <= 8, "{}", phase.peak_in_flight);
            sent += phase.scheduled;
        }
        let measured = report.measured();
        assert!(measured.peak_in_flight >= 2, "{}", measured.peak_in_flight);
        // At most 8 streams × (1 s / 20 ms), plus each stream's last; at
        // least a fifth of that on a loaded machine.
        assert!(
            (80..=408).contains(&measured.completed),
            "{}",
            measured.completed
        );
        assert_eq!(state.requests.load(Ordering::Relaxed), sent);
        // Within the histogram's three significant digits of 20 ms.
        assert!(measured.service_time.min() >= 19_900_000);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn closed_loop_streams_run_on_a_thread_per_shard() {
        // 8 streams over 4 connections on 2 threads, each answer held
        // 20 ms. Every request is numbered once, and each was made on the
        // thread that owns its connection.
        let (addr, state) = server(Protocol::Http2, true).await;
        let seen: Arc<StdMutex<Vec<(u64, String)>>> = Arc::default();
        let log = Arc::clone(&seen);
        let source: Arc<dyn RequestSource> = Arc::new(move |seq: u64| {
            let thread = std::thread::current().name().unwrap_or("").to_owned();
            log.lock().unwrap().push((seq, thread));
            let mut request = Request::new(Full::new(Bytes::new()));
            *request.uri_mut() = "/sleep/20".parse().unwrap();
            request
        });
        let schedule = Schedule::constant(1.0, Duration::from_millis(600))
            .with_warmup(1.0, Duration::from_millis(100));
        let mut config = LoadConfig::new(addr, Protocol::Http2, schedule);
        config.connections = 4;
        config.streams = Some(8);
        config.threads = 2;
        let report = run(config, source).await.unwrap();
        assert_eq!(state.connections.load(Ordering::Relaxed), 4);
        let sent: u64 = report.phases.iter().map(|p| p.scheduled).sum();
        let measured = report.measured();
        assert_eq!(measured.errors.total(), 0, "{:?}", measured.errors);
        assert_eq!(measured.scheduled, measured.completed);
        assert!(measured.completed >= 40, "{}", measured.completed);
        // Both threads' streams were on the wire at once.
        assert!(
            (5..=8).contains(&measured.peak_in_flight),
            "{}",
            measured.peak_in_flight
        );
        assert_eq!(measured.service_time.len(), measured.completed);
        assert_eq!(state.requests.load(Ordering::Relaxed), sent);
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len() as u64, sent);
        let mut seqs: Vec<u64> = seen.iter().map(|(seq, _)| *seq).collect();
        seqs.sort_unstable();
        seqs.dedup();
        assert_eq!(seqs.len(), seen.len(), "a sequence number was used twice");
        for (seq, thread) in seen.iter() {
            assert_eq!(thread, &format!("load-{}", seq % 2), "request {seq}");
        }
    }

    #[tokio::test]
    async fn one_thread_runs_the_streams_on_the_callers_runtime() {
        let (addr, _state) = server(Protocol::Http2, true).await;
        let threads: Arc<StdMutex<Vec<String>>> = Arc::default();
        let log = Arc::clone(&threads);
        let source: Arc<dyn RequestSource> = Arc::new(move |seq: u64| {
            let name = std::thread::current().name().unwrap_or("").to_owned();
            log.lock().unwrap().push(name);
            get("/").request(seq)
        });
        let mut config = LoadConfig::new(
            addr,
            Protocol::Http2,
            Schedule::constant(1.0, Duration::from_millis(100)),
        );
        config.connections = 4;
        config.streams = Some(4);
        config.threads = 1;
        let report = run(config, source).await.unwrap();
        assert!(report.measured().completed > 0);
        let here = std::thread::current().name().unwrap_or("").to_owned();
        assert!(threads.lock().unwrap().iter().all(|t| *t == here));
    }

    #[test]
    fn shards_own_their_connections_and_streams() {
        // The benchmark's shape: 64 streams over 4 connections on 2 CPUs.
        let shards = Shard::split(4, 64, 2);
        assert_eq!(shards.len(), 2);
        for (index, shard) in shards.iter().enumerate() {
            assert_eq!(shard.connections, 2);
            assert_eq!(shard.streams.len(), 32);
            // Streams 0, 2, 4.. (connections 0 and 2) on the first.
            assert_eq!(&shard.streams[..4], &[0, 1, 0, 1]);
            assert_eq!((shard.first_seq, shard.stride), (index as u64, 2));
        }
        // Uneven: 3 connections on 2 threads, 7 streams.
        let shards = Shard::split(3, 7, 2);
        assert_eq!(
            shards,
            vec![
                Shard {
                    connections: 2,
                    streams: vec![0, 1, 0, 1, 0],
                    first_seq: 0,
                    stride: 2,
                },
                Shard {
                    connections: 1,
                    streams: vec![0, 0],
                    first_seq: 1,
                    stride: 2,
                },
            ]
        );
        // More threads than connections: one per connection.
        assert_eq!(Shard::split(2, 8, 16).len(), 2);
        // Fewer streams than threads: shards without a stream are dropped
        // and the rest renumbered.
        let shards = Shard::split(4, 1, 4);
        assert_eq!(shards.len(), 1);
        assert_eq!(shards[0].streams, vec![0]);
        assert_eq!((shards[0].first_seq, shards[0].stride), (0, 1));
        assert_eq!(Shard::split(1, 3, 1)[0].streams, vec![0, 0, 0]);
    }

    #[test]
    fn load_threads_default_to_the_cpus_available() {
        let config = LoadConfig::new(
            "127.0.0.1:9".parse().unwrap(),
            Protocol::Http2,
            Schedule::constant(1.0, Duration::from_secs(1)),
        );
        assert_eq!(config.threads, available_cpus());
        assert!(config.threads >= 1);
        assert_eq!(
            LoadError::NoThreads.to_string(),
            "a load needs at least one thread"
        );
        assert_eq!(
            LoadError::Thread("no memory".into()).to_string(),
            "cannot start a load thread: no memory"
        );
    }

    #[tokio::test]
    async fn closed_loop_streams_pause_between_failed_connects() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let mut config = LoadConfig::new(
            addr,
            Protocol::Http2,
            Schedule::constant(1.0, Duration::from_millis(200)),
        );
        config.streams = Some(2);
        config.connections = 2;
        let report = run(config, get("/")).await.unwrap();
        let m = report.measured();
        assert_eq!(m.completed, 0);
        assert_eq!(m.errors.connect, m.scheduled);
        // Each stream tries at most once every 10 ms.
        assert!((2..=44).contains(&m.errors.connect), "{}", m.errors.connect);
    }

    #[tokio::test]
    async fn closed_loop_streams_need_http2_and_a_stream() {
        let schedule = Schedule::constant(1.0, Duration::from_millis(10));
        let addr: SocketAddr = "127.0.0.1:9".parse().unwrap();
        let mut config = LoadConfig::new(addr, Protocol::Http1, schedule.clone());
        config.streams = Some(4);
        assert_eq!(
            run(config, get("/")).await.err(),
            Some(LoadError::StreamsNeedHttp2)
        );
        let mut config = LoadConfig::new(addr, Protocol::Http2, schedule);
        config.streams = Some(0);
        assert_eq!(
            run(config, get("/")).await.err(),
            Some(LoadError::NoStreams)
        );
        assert_eq!(
            LoadError::StreamsNeedHttp2.to_string(),
            "closed-loop streams need HTTP/2"
        );
        assert_eq!(
            LoadError::NoStreams.to_string(),
            "a closed-loop load needs at least one stream"
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn multiplexes_over_one_http2_connection() {
        let (addr, state) = server(Protocol::Http2, true).await;
        let mut config = LoadConfig::new(
            addr,
            Protocol::Http2,
            Schedule::constant(400.0, Duration::from_millis(500)),
        );
        config.connections = 1;
        config.authority = "example.test".to_owned();
        let report = run(config, get("/status/204")).await.unwrap();
        let phase = &report.phases[0];
        assert_eq!(phase.completed, 200, "{:?}", phase.errors);
        assert_eq!(phase.status_classes, [0, 200, 0, 0, 0]);
        assert_eq!(state.http2.load(Ordering::Relaxed), 200);
        assert_eq!(state.connections.load(Ordering::Relaxed), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http2_requests_overlap_on_one_connection() {
        // 100 ms responses at 100 per second on one connection: only
        // concurrent streams keep the response time near 100 ms.
        let (addr, _) = server(Protocol::Http2, true).await;
        let mut config = LoadConfig::new(
            addr,
            Protocol::Http2,
            Schedule::constant(100.0, Duration::from_millis(500)),
        );
        config.connections = 1;
        let report = run(config, get("/sleep/100")).await.unwrap();
        let phase = &report.phases[0];
        assert_eq!(phase.completed, 50, "{:?}", phase.errors);
        assert!(
            phase.response_time.max() < 400_000_000,
            "{}",
            phase.response_time.max()
        );
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_stepped_schedule_reports_each_step() {
        let (addr, state) = server(Protocol::Http1, true).await;
        let schedule = Schedule::stepped(100.0, 200.0, 2, Duration::from_millis(500))
            .with_warmup(50.0, Duration::from_millis(200));
        assert_eq!(schedule.duration(), Duration::from_millis(1200));
        let names: Vec<_> = schedule.phases().iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["warmup", "step-1", "step-2"]);
        let mut config = LoadConfig::new(addr, Protocol::Http1, schedule);
        config.connections = 4;
        let report = run(config, get("/status/404")).await.unwrap();
        let counts: Vec<_> = report
            .phases
            .iter()
            .map(|p| (p.scheduled, p.completed))
            .collect();
        assert_eq!(counts, [(10, 10), (50, 50), (150, 150)]);
        assert!(report.phases[0].warmup);
        for phase in &report.phases {
            assert_eq!(phase.response_time.len(), phase.completed);
            assert_eq!(phase.status_classes[3], phase.completed);
        }
        let measured = report.measured();
        assert_eq!(measured.name, "measured");
        assert_eq!(measured.scheduled, 200);
        assert_eq!(measured.completed, 200);
        assert_eq!(measured.duration, Duration::from_secs(1));
        assert_eq!(measured.rate, 200.0);
        assert_eq!(measured.response_time.len(), 200);
        assert_eq!(state.requests.load(Ordering::Relaxed), 210);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_stall_shows_in_response_time_but_hides_from_service_time() {
        let (addr, state) = server(Protocol::Http1, true).await;
        let mut config = LoadConfig::new(
            addr,
            Protocol::Http1,
            Schedule::constant(500.0, Duration::from_secs(1)),
        );
        config.connections = 2;
        let stall = Arc::clone(&state);
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(400)).await;
            stall.stall(Duration::from_millis(100));
        });
        let report = run(config, get("/")).await.unwrap();
        let phase = &report.phases[0];
        assert_eq!(phase.completed, 500, "{:?}", phase.errors);
        // About 50 of the 500 requests were due during the stall, waiting
        // up to 100 ms each: well over 1% of them took 80 ms or more.
        let response_p99 = phase.response_time.value_at_quantile(0.99);
        assert!(response_p99 >= 80_000_000, "response p99 {response_p99}");
        assert!(phase.response_time.max() >= 95_000_000);
        // Only the two requests on the wire saw it as service time.
        let service_p99 = phase.service_time.value_at_quantile(0.99);
        assert!(service_p99 < response_p99, "service p99 {service_p99}");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn timeouts_count_requests_that_waited_too_long() {
        let (addr, _) = server(Protocol::Http1, true).await;
        let mut config = LoadConfig::new(
            addr,
            Protocol::Http1,
            Schedule::constant(50.0, Duration::from_millis(200)),
        );
        config.connections = 1;
        config.timeout = Duration::from_millis(100);
        let report = run(config, get("/sleep/300")).await.unwrap();
        let phase = &report.phases[0];
        assert_eq!(phase.scheduled, 10);
        assert_eq!(phase.completed, 0);
        assert_eq!(phase.errors.timeout, 10);
        assert!(phase.response_time.is_empty());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn http2_streams_time_out_on_their_own() {
        let (addr, _) = server(Protocol::Http2, true).await;
        let mut config = LoadConfig::new(
            addr,
            Protocol::Http2,
            Schedule::constant(50.0, Duration::from_millis(200)),
        );
        config.connections = 1;
        config.timeout = Duration::from_millis(100);
        let report = run(config, get("/sleep/300")).await.unwrap();
        assert_eq!(report.phases[0].errors.timeout, 10);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn reconnects_when_the_server_closes_each_connection() {
        let (addr, state) = server(Protocol::Http1, false).await;
        let mut config = LoadConfig::new(
            addr,
            Protocol::Http1,
            Schedule::constant(100.0, Duration::from_millis(300)),
        );
        config.connections = 1;
        let report = run(config, get("/")).await.unwrap();
        let phase = &report.phases[0];
        assert_eq!(phase.completed, 30, "{:?}", phase.errors);
        assert_eq!(state.connections.load(Ordering::Relaxed), 30);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn counts_connect_failures() {
        // A port that was free a moment ago refuses connections.
        let addr = TcpListener::bind("127.0.0.1:0")
            .await
            .unwrap()
            .local_addr()
            .unwrap();
        for protocol in [Protocol::Http1, Protocol::Http2] {
            let config = LoadConfig::new(
                addr,
                protocol,
                Schedule::constant(100.0, Duration::from_millis(100)),
            );
            let report = run(config, get("/")).await.unwrap();
            assert_eq!(
                report.phases[0].errors,
                Errors {
                    connect: 10,
                    timeout: 0,
                    other: 0,
                    grpc: 0
                }
            );
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn an_http1_only_server_fails_http2_requests() {
        // HTTP/2 prior knowledge against an HTTP/1.1-only server.
        let (addr, _) = server(Protocol::Http1, true).await;
        let mut config = LoadConfig::new(
            addr,
            Protocol::Http2,
            Schedule::constant(20.0, Duration::from_millis(100)),
        );
        config.connections = 1;
        config.timeout = Duration::from_millis(500);
        let report = run(config, get("/")).await.unwrap();
        let phase = &report.phases[0];
        assert_eq!(phase.completed, 0);
        assert_eq!(phase.errors.total(), 2);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_dropped_connection_counts_as_other() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            // Read the request, then hang up without answering.
            while let Ok((mut stream, _)) = listener.accept().await {
                use tokio::io::AsyncReadExt;
                let mut buf = [0u8; 1024];
                let _ = stream.read(&mut buf).await;
            }
        });
        let mut config = LoadConfig::new(
            addr,
            Protocol::Http1,
            Schedule::constant(20.0, Duration::from_millis(100)),
        );
        config.connections = 1;
        let report = run(config, get("/")).await.unwrap();
        assert_eq!(
            report.phases[0].errors,
            Errors {
                connect: 0,
                timeout: 0,
                other: 2,
                grpc: 0
            }
        );
    }

    #[tokio::test]
    async fn a_pause_sends_nothing() {
        let addr: SocketAddr = "127.0.0.1:9".parse().unwrap();
        let config = LoadConfig::new(
            addr,
            Protocol::Http1,
            Schedule::new(vec![Phase::new("idle", 0.0, Duration::from_millis(10))]),
        );
        let report = run(config, get("/")).await.unwrap();
        assert_eq!(report.phases[0].scheduled, 0);
        assert_eq!(report.phases[0].throughput(), 0.0);
        let measured = report.measured();
        assert_eq!(measured.rate, 0.0);
        let mut empty = report.clone();
        empty.phases.clear();
        assert_eq!(empty.measured().throughput(), 0.0);
    }

    #[tokio::test]
    async fn rejects_configs_it_cannot_run() {
        let addr: SocketAddr = "127.0.0.1:9".parse().unwrap();
        let good = || {
            LoadConfig::new(
                addr,
                Protocol::Http1,
                Schedule::constant(1.0, Duration::from_secs(1)),
            )
        };
        let cases = [
            (
                LoadConfig {
                    schedule: Schedule::new(vec![]),
                    ..good()
                },
                LoadError::NoPhases,
            ),
            (
                LoadConfig {
                    schedule: Schedule::constant(f64::NAN, Duration::from_secs(1)),
                    ..good()
                },
                LoadError::InvalidRate {
                    phase: "constant".into(),
                },
            ),
            (
                LoadConfig {
                    schedule: Schedule::constant(-1.0, Duration::from_secs(1)),
                    ..good()
                },
                LoadError::InvalidRate {
                    phase: "constant".into(),
                },
            ),
            (
                LoadConfig {
                    connections: 0,
                    ..good()
                },
                LoadError::NoConnections,
            ),
            (
                LoadConfig {
                    timeout: Duration::ZERO,
                    ..good()
                },
                LoadError::ZeroTimeout,
            ),
            (
                LoadConfig {
                    authority: "bad host".into(),
                    ..good()
                },
                LoadError::InvalidAuthority("bad host".into()),
            ),
            (
                LoadConfig {
                    threads: 0,
                    ..good()
                },
                LoadError::NoThreads,
            ),
        ];
        for (config, expected) in cases {
            let err = run(config, get("/")).await.unwrap_err();
            assert!(!err.to_string().is_empty());
            assert_eq!(err, expected);
        }
    }

    #[test]
    fn requests_are_addressed_for_the_protocol() {
        let addr: SocketAddr = "127.0.0.1:8080".parse().unwrap();
        let source: Arc<dyn RequestSource> = Arc::new(|seq: u64| {
            let mut request = Request::new(Full::new(Bytes::new()));
            *request.uri_mut() = format!("http://ignored/k/{seq}?v=1").parse().unwrap();
            if seq == 1 {
                request
                    .headers_mut()
                    .insert(header::HOST, HeaderValue::from_static("custom"));
            }
            request
        });
        let config = LoadConfig::new(
            addr,
            Protocol::Http1,
            Schedule::constant(1.0, Duration::from_secs(1)),
        );
        let h1 = Target::new(&config, Arc::clone(&source)).unwrap();
        let request = h1.request(0);
        assert_eq!(request.uri(), "/k/0?v=1");
        assert_eq!(request.version(), Version::HTTP_11);
        assert_eq!(request.headers()[header::HOST], "127.0.0.1:8080");
        assert_eq!(h1.request(1).headers()[header::HOST], "custom");

        let config = LoadConfig::new(
            addr,
            Protocol::Http2,
            Schedule::constant(1.0, Duration::from_secs(1)),
        );
        let h2 = Target::new(&config, source).unwrap();
        let request = h2.request(1);
        assert_eq!(request.uri(), "http://127.0.0.1:8080/k/1?v=1");
        assert_eq!(request.version(), Version::HTTP_2);
        assert!(!request.headers().contains_key(header::HOST));

        // A source with no path asks for `/`; a bad one leaves the default.
        let none = Target::new(&config, Arc::new(Get("not a path".into()))).unwrap();
        assert_eq!(none.request(0).uri(), "http://127.0.0.1:8080/");
    }

    #[test]
    fn phases_count_requests_due_before_their_end() {
        assert_eq!(
            Phase::new("a", 200.0, Duration::from_secs(1)).requests(),
            200
        );
        assert_eq!(
            Phase::new("a", 300.0, Duration::from_millis(500)).requests(),
            150
        );
        assert_eq!(Phase::new("a", 0.1, Duration::from_secs(30)).requests(), 3);
        assert_eq!(
            Phase::new("a", 3.0, Duration::from_millis(500)).requests(),
            2
        );
        assert_eq!(Phase::new("a", 0.0, Duration::from_secs(5)).requests(), 0);
        let phase = Phase::new("a", 4.0, Duration::from_secs(1));
        assert_eq!(phase.offset(3), Duration::from_millis(750));
        assert!(!phase.warmup);
        assert!(phase.warmup().warmup);
    }
}
