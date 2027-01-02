//! Fire-and-forget request mirroring, as Envoy's `request_mirror_policies`
//! and NGINX's `mirror` send a copy of live traffic to a shadow cluster.
//!
//! A [`Mirror`] is handed each request of a route before it is forwarded.
//! [`Mirror::tee`] decides whether this request is mirrored and returns the
//! request to forward, whose body is a [`Tee`]: as the primary path reads
//! the body, every frame is passed on to it unchanged and a copy of it
//! (the same [`Bytes`], counted, never copied) is queued for the mirror,
//! which is sent from a task of its own. The mirror's response is read and
//! thrown away.
//!
//! The primary never waits for the mirror:
//!
//! - **The tee never blocks.** A copy is queued without waiting for room,
//!   whatever the mirror's pace. The queue cannot grow without bound
//!   because a mirrored body is capped: a body that grows past
//!   [`MirrorPolicy::max_body_bytes`] aborts the mirror (the shadow gets a
//!   broken body, never a truncated one that looks whole) and its queue is
//!   dropped, so at most the cap is ever held per request. A body whose
//!   declared length is already over the cap is not mirrored at all.
//! - **Its own deadline.** Sending, the response head and reading its body
//!   are all held to [`MirrorPolicy::timeout`], counted from the tee, in
//!   the mirror's task. When it runs out the copy counts as timed out and
//!   gives back its place under `max_in_flight`; a target whose
//!   [`MirrorTarget::linger`] is zero drops it there (an HTTP/2 shadow
//!   cancels its stream), while one that lingers keeps waiting for the
//!   late answer that long, so an HTTP/1.1 connection is kept rather than
//!   closed and opened again for the next copy. The primary's timeout is
//!   untouched.
//! - **A bounded number at once.** At most
//!   [`MirrorPolicy::max_in_flight`] mirrors of one [`Mirror`] run at
//!   once; a request that finds them all busy is simply not mirrored, so a
//!   shadow that stops answering costs a fixed number of tasks and
//!   connections, not one per request. The target may refuse a copy too,
//!   before the copy is built, when it has no connection to spare
//!   ([`Refused`]); that request is not mirrored either, and costs no
//!   allocation.
//! - **Beside the primaries.** The copy's task runs on the runtime that
//!   teed the request. A thread of its own for the copies cost the
//!   primaries' p99 about 11% more than the workers did, as a third busy
//!   thread on the same cores ([docs/benchmarks/mirroring.md]), so it was
//!   retired.
//! - **Gathered, when the target gathers.** A copy with no body can join
//!   a batch of copies to the same endpoint ([`MirrorTarget::gather`]),
//!   encoded from the primary's head with nothing built or cloned, and
//!   go with them in one write; it keeps its own place under
//!   `max_in_flight` and its own counts, told by the batch
//!   ([`Joined`]).
//! - **No feedback.** Nothing the mirror does reaches the primary: its
//!   errors, its status and its body end in [`MirrorStats`].
//!
//! Requests are sampled by [`MirrorPolicy::sample_per_million`], a share
//! in millionths drawn from the [`Rng`] (Envoy's `runtime_fraction` with a
//! `MILLION` denominator). As in Envoy, the copy's `Host` gets `-shadow`
//! appended to its host name (`api.example.com:8080` becomes
//! `api.example.com-shadow:8080`) unless the policy turns that off, so the
//! shadow and its logs can tell mirrored traffic from real traffic.
//!
//! When the primary path stops reading the body before its end, because
//! the client went away or the request failed, the [`Tee`] is dropped and
//! the mirror's body breaks, so a request is mirrored whole or not at all.
//!
//! [docs/benchmarks/mirroring.md]: https://github.com/laiwf94/edgefront/blob/main/docs/benchmarks/mirroring.md

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use edgefront_core::body::{Body, BoxError};
use http::header::{self, HeaderValue};
use http::uri::Authority;
use http::{HeaderMap, Request, Response, Uri};
use http_body_util::BodyExt;
use hyper::body::{Body as HttpBody, Frame, SizeHint};
use tokio::sync::mpsc;

use crate::balancer::rng::Rng;
use crate::protocol::Upstream;

/// The denominator of [`MirrorPolicy::sample_per_million`].
pub const MILLION: u32 = 1_000_000;

/// The suffix the copy's host name gets.
pub const SHADOW_SUFFIX: &str = "-shadow";

/// How a route mirrors its requests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MirrorPolicy {
    /// The share of requests mirrored, in millionths: `1_000_000` mirrors
    /// every request, `10_000` one in a hundred, `0` none.
    pub sample_per_million: u32,
    /// The largest body mirrored. A request whose body is longer is not
    /// mirrored, or has its mirror aborted once the body passes the cap.
    pub max_body_bytes: usize,
    /// How long one mirror may take, from the tee to the end of the
    /// shadow's response body.
    pub timeout: Duration,
    /// The most mirrors running at once.
    pub max_in_flight: usize,
    /// Append [`SHADOW_SUFFIX`] to the copy's host name.
    pub shadow_host_suffix: bool,
}

impl Default for MirrorPolicy {
    /// Every request, bodies up to 64 KiB, a one-second deadline, 256 at
    /// once and the `-shadow` suffix.
    fn default() -> Self {
        MirrorPolicy {
            sample_per_million: MILLION,
            max_body_bytes: 64 << 10,
            timeout: Duration::from_secs(1),
            max_in_flight: 256,
            shadow_host_suffix: true,
        }
    }
}

impl MirrorPolicy {
    /// The policy, or why it cannot be used.
    pub fn validate(&self) -> Result<(), String> {
        if self.sample_per_million > MILLION {
            return Err(format!(
                "mirror sample {} is over {MILLION} per million",
                self.sample_per_million
            ));
        }
        if self.timeout.is_zero() {
            return Err("mirror timeout must be above zero".into());
        }
        if self.max_in_flight == 0 {
            return Err("mirror max_in_flight must be at least 1".into());
        }
        Ok(())
    }
}

/// The future a [`MirrorTarget`] answers with.
pub type MirrorFuture = Pin<Box<dyn Future<Output = Result<Response<Body>, BoxError>> + Send>>;

/// Room a [`MirrorTarget`] took for one copy: called with the copy, it
/// starts sending it. Dropped uncalled, it gives the room back.
pub type Reserved = Box<dyn FnOnce(Request<Body>) -> MirrorFuture + Send>;

/// A target had no room for a copy, so it was not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refused;

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the shadow has no connection to spare")
    }
}

impl std::error::Error for Refused {}

/// Where mirrored requests go: the shadow cluster.
pub trait MirrorTarget: Send + Sync + 'static {
    /// Takes room for a copy of a request with the primary's `headers`
    /// (before the shadow suffix), or refuses it at once when the target
    /// cannot take it now. Called on the primary's path before the copy
    /// is built, so a refused copy costs no allocation; it must not wait.
    ///
    /// The [`Reserved`] is called with the copy, whose URI is in origin
    /// form (`/path?query`) as the primary's was, in the copy's task on
    /// the runtime that teed the request; its future answers once the
    /// response head has arrived.
    fn reserve(&self, headers: &HeaderMap) -> Result<Reserved, Refused>;

    /// How long a copy that ran out of time keeps waiting for its answer
    /// before it is dropped. Zero drops it at the deadline.
    fn linger(&self) -> Duration {
        Duration::ZERO
    }

    /// Whether the target gathers copies with no body into batches
    /// ([`MirrorTarget::gather`]). Asked before anything is built for
    /// the gather, so a target that does not costs a call.
    fn gathers(&self) -> bool {
        false
    }

    /// Takes a copy with no body into the batch of the endpoint it goes
    /// to, which sends it with the others and tells `joined` how it went,
    /// or refuses it at once when there is no room for the batch it would
    /// open. [`Gather::Alone`] hands `joined` back for a copy the target
    /// cannot gather, which then goes on its own by
    /// [`MirrorTarget::reserve`]. Called on the primary's path; it must
    /// not wait.
    fn gather(&self, copy: &CopyOf<'_>, joined: Joined) -> Result<(), Gather> {
        let _ = copy;
        Err(Gather::Alone(joined))
    }
}

/// A copy to gather, read from the primary's request as it is: nothing
/// of it is built or cloned before the target encodes it.
#[derive(Debug, Clone, Copy)]
pub struct CopyOf<'a> {
    pub method: &'a http::Method,
    /// In origin form, as the primary's.
    pub uri: &'a Uri,
    /// The primary's headers, `Host` without the shadow suffix.
    pub headers: &'a HeaderMap,
    /// Whether the copy's `Host` gets [`SHADOW_SUFFIX`].
    pub shadow_host_suffix: bool,
}

/// Why [`MirrorTarget::gather`] did not take a copy.
#[derive(Debug)]
pub enum Gather {
    /// No room for a batch now: the copy is not sent.
    Refused,
    /// The copy cannot be gathered; it goes on its own.
    Alone(Joined),
}

/// A gathered copy's place under `max_in_flight`, its deadline and its
/// counts, held by the batch it joined until the batch tells how the
/// copy went. Dropped untold, it gives its place back and counts
/// nothing.
pub struct Joined {
    slot: Option<Slot>,
    stats: Arc<MirrorStats>,
    deadline: tokio::time::Instant,
    linger: Duration,
}

impl fmt::Debug for Joined {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Joined")
            .field("deadline", &self.deadline)
            .field("in_flight", &self.slot.is_some())
            .finish_non_exhaustive()
    }
}

impl Joined {
    /// When the copy runs out of time: the mirror's timeout after its tee.
    pub fn deadline(&self) -> tokio::time::Instant {
        self.deadline
    }

    /// How long a copy that ran out of time keeps waiting for its answer.
    pub fn linger(&self) -> Duration {
        self.linger
    }

    /// The shadow answered the copy and its body was read to the end.
    pub fn answered(self) {
        bump(&self.stats.answered);
    }

    /// The copy could not be sent, or its answer broke.
    pub fn failed(self) {
        bump(&self.stats.failed);
    }

    /// The copy went, but an answer before it in its batch closed or broke
    /// the connection, so it was never answered.
    pub fn lost(self) {
        bump(&self.stats.lost);
    }

    /// The copy ran out of time: counted, and its place under
    /// `max_in_flight` given back while its batch lingers.
    pub fn timed_out(&mut self) {
        if self.slot.take().is_some() {
            bump(&self.stats.timed_out);
        }
    }
}

/// A [`MirrorTarget`] that sends every copy to one endpoint over a
/// cluster's [`Upstream`].
pub struct EndpointTarget {
    upstream: Arc<Upstream>,
    authority: Authority,
}

impl EndpointTarget {
    /// Copies go to `authority` (`host:port`) through `upstream`.
    pub fn new(upstream: Arc<Upstream>, authority: Authority) -> EndpointTarget {
        EndpointTarget {
            upstream,
            authority,
        }
    }
}

impl fmt::Debug for EndpointTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EndpointTarget")
            .field("authority", &self.authority)
            .finish_non_exhaustive()
    }
}

impl MirrorTarget for EndpointTarget {
    fn reserve(&self, _: &HeaderMap) -> Result<Reserved, Refused> {
        let upstream = Arc::clone(&self.upstream);
        let authority = self.authority.clone();
        Ok(Box::new(move |mut req: Request<Body>| {
            let pq = req.uri().path_and_query().map_or("/", |pq| pq.as_str());
            let uri = Uri::try_from(format!("http://{authority}{pq}"));
            Box::pin(async move {
                *req.uri_mut() = uri?;
                let (resp, _) = upstream.send(req).await?;
                Ok(resp.map(|b| b.boxed()))
            }) as MirrorFuture
        }))
    }
}

/// What the mirrors of one [`Mirror`] did, counted since it was made.
#[derive(Debug, Default)]
pub struct MirrorStats {
    sampled_out: AtomicU64,
    overflow: AtomicU64,
    refused: AtomicU64,
    too_large: AtomicU64,
    started: AtomicU64,
    answered: AtomicU64,
    failed: AtomicU64,
    timed_out: AtomicU64,
    aborted: AtomicU64,
    gathered: AtomicU64,
    lost: AtomicU64,
}

/// A copy of [`MirrorStats`] at one moment.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MirrorCounts {
    /// Requests left out by sampling.
    pub sampled_out: u64,
    /// Requests not mirrored because `max_in_flight` mirrors were running.
    pub overflow: u64,
    /// Requests not mirrored because the target refused the copy: it had
    /// no connection to spare.
    pub refused: u64,
    /// Requests not mirrored, or mirrors aborted, because the body was
    /// over `max_body_bytes`.
    pub too_large: u64,
    /// Mirrors started.
    pub started: u64,
    /// Mirrors the shadow answered, whatever the status, and whose body
    /// was read to its end.
    pub answered: u64,
    /// Mirrors the shadow could not be sent or broke.
    pub failed: u64,
    /// Mirrors that ran out of time, whether or not a lingering target
    /// got its answer later.
    pub timed_out: u64,
    /// Mirrors whose body broke on the primary side: the client went away
    /// or the primary stopped reading before the end.
    pub aborted: u64,
    /// Mirrors started in a batch, gathered with others to the same
    /// endpoint ([`MirrorTarget::gather`]); counted in `started` too.
    pub gathered: u64,
    /// Gathered mirrors sent but never answered, because an answer before
    /// them in their batch closed or broke the connection, as a shadow
    /// that does not take pipelined requests does.
    pub lost: u64,
}

impl MirrorStats {
    /// The counts now.
    pub fn counts(&self) -> MirrorCounts {
        let get = |c: &AtomicU64| c.load(Ordering::Relaxed);
        MirrorCounts {
            sampled_out: get(&self.sampled_out),
            overflow: get(&self.overflow),
            refused: get(&self.refused),
            too_large: get(&self.too_large),
            started: get(&self.started),
            answered: get(&self.answered),
            failed: get(&self.failed),
            timed_out: get(&self.timed_out),
            aborted: get(&self.aborted),
            gathered: get(&self.gathered),
            lost: get(&self.lost),
        }
    }
}

fn bump(c: &AtomicU64) {
    c.fetch_add(1, Ordering::Relaxed);
}

/// A route's mirroring: the policy, the shadow and the counters.
pub struct Mirror {
    policy: MirrorPolicy,
    target: Arc<dyn MirrorTarget>,
    rng: Arc<dyn Rng>,
    in_flight: Arc<AtomicUsize>,
    stats: Arc<MirrorStats>,
}

impl fmt::Debug for Mirror {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mirror")
            .field("policy", &self.policy)
            .field("in_flight", &self.in_flight())
            .field("stats", &self.stats.counts())
            .finish_non_exhaustive()
    }
}

impl Mirror {
    /// Mirroring under `policy` to `target`, sampled with `rng`.
    pub fn new(
        policy: MirrorPolicy,
        target: Arc<dyn MirrorTarget>,
        rng: Arc<dyn Rng>,
    ) -> Result<Mirror, String> {
        policy.validate()?;
        Ok(Mirror {
            policy,
            target,
            rng,
            in_flight: Arc::new(AtomicUsize::new(0)),
            stats: Arc::new(MirrorStats::default()),
        })
    }

    /// The same mirroring sending its copies to `target` instead. The
    /// policy, the generator, the mirrors running and the counters are
    /// shared with `self`, so a route whose shadow cluster is rebuilt, by
    /// a reload or a discovery change, keeps one `max_in_flight` and one
    /// set of counts across the change.
    pub fn retarget(&self, target: Arc<dyn MirrorTarget>) -> Mirror {
        Mirror {
            policy: self.policy.clone(),
            target,
            rng: Arc::clone(&self.rng),
            in_flight: Arc::clone(&self.in_flight),
            stats: Arc::clone(&self.stats),
        }
    }

    /// The policy.
    pub fn policy(&self) -> &MirrorPolicy {
        &self.policy
    }

    /// The counters.
    pub fn stats(&self) -> &MirrorStats {
        &self.stats
    }

    /// The mirrors running now.
    pub fn in_flight(&self) -> usize {
        self.in_flight.load(Ordering::Acquire)
    }

    /// Whether this request falls in the sample. Takes no draw at 0 or at
    /// a million, so a route that mirrors everything or nothing does not
    /// advance the generator.
    pub fn sampled(&self) -> bool {
        match self.policy.sample_per_million {
            0 => false,
            MILLION.. => true,
            n => self.rng.below(MILLION as usize) < n as usize,
        }
    }

    /// Draws whether this request is mirrored, and counts it as sampled
    /// out when it is not. A caller that has to build the request for
    /// [`Mirror::tee_sampled`] asks this first, so a request left out
    /// costs only the draw.
    pub fn sample(&self) -> bool {
        let sampled = self.sampled();
        if !sampled {
            bump(&self.stats.sampled_out);
        }
        sampled
    }

    /// The request to forward, and when it is mirrored, the start of its
    /// mirror. Never waits; must be called inside a tokio runtime.
    pub fn tee<B>(&self, req: Request<B>) -> Request<Tee<B>>
    where
        B: HttpBody<Data = Bytes> + Unpin,
        B::Error: fmt::Display,
    {
        if !self.sample() {
            return req.map(Tee::passthrough);
        }
        self.tee_sampled(req)
    }

    /// [`Mirror::tee`] for a request [`Mirror::sample`] has already drawn
    /// into the sample: no second draw, and not counted as sampled out.
    pub fn tee_sampled<B>(&self, req: Request<B>) -> Request<Tee<B>>
    where
        B: HttpBody<Data = Bytes> + Unpin,
        B::Error: fmt::Display,
    {
        if declared_length(&req).is_some_and(|n| n > self.policy.max_body_bytes as u64) {
            bump(&self.stats.too_large);
            return req.map(Tee::passthrough);
        }
        let Some(mut slot) = Slot::take(&self.in_flight, self.policy.max_in_flight) else {
            bump(&self.stats.overflow);
            return req.map(Tee::passthrough);
        };
        // A copy with no body can go with others to its endpoint, encoded
        // straight from the primary's head.
        if req.body().is_end_stream() && self.target.gathers() {
            let joined = Joined {
                slot: Some(slot),
                stats: Arc::clone(&self.stats),
                deadline: tokio::time::Instant::now() + self.policy.timeout,
                linger: self.target.linger(),
            };
            let copy = CopyOf {
                method: req.method(),
                uri: req.uri(),
                headers: req.headers(),
                shadow_host_suffix: self.policy.shadow_host_suffix,
            };
            // Counted first: a batch may end before `gather` returns.
            bump(&self.stats.started);
            bump(&self.stats.gathered);
            let unbump = || {
                self.stats.started.fetch_sub(1, Ordering::Relaxed);
                self.stats.gathered.fetch_sub(1, Ordering::Relaxed);
            };
            match self.target.gather(&copy, joined) {
                Ok(()) => return req.map(Tee::passthrough),
                Err(Gather::Refused) => {
                    unbump();
                    bump(&self.stats.refused);
                    return req.map(Tee::passthrough);
                }
                Err(Gather::Alone(joined)) => {
                    unbump();
                    slot = joined
                        .slot
                        .expect("a copy handed back untold keeps its place");
                }
            }
        }
        // Before anything is built: a target with no room costs no more.
        let Ok(reserved) = self.target.reserve(req.headers()) else {
            bump(&self.stats.refused);
            return req.map(Tee::passthrough);
        };

        let mut copy = Request::new(());
        *copy.method_mut() = req.method().clone();
        *copy.uri_mut() = req.uri().clone();
        *copy.version_mut() = req.version();
        *copy.headers_mut() = req.headers().clone();
        if self.policy.shadow_host_suffix {
            shadow_host(&mut copy);
        }

        let (tx, copy) = if req.body().is_end_stream() {
            (None, copy.map(|()| edgefront_core::body::empty()))
        } else {
            let (tx, rx) = mpsc::unbounded_channel();
            (Some(tx), copy.map(|()| Copied { rx }.boxed()))
        };
        bump(&self.stats.started);
        let req = req.map(|body| Tee {
            inner: body,
            sent: 0,
            cap: self.policy.max_body_bytes,
            stats: tx.is_some().then(|| Arc::clone(&self.stats)),
            tx,
        });

        let stats = Arc::clone(&self.stats);
        let deadline = tokio::time::Instant::now() + self.policy.timeout;
        let linger = self.target.linger();
        let task = async move {
            let run = async {
                let resp = reserved(copy).await?;
                let mut body = resp.into_body();
                while let Some(frame) = body.frame().await {
                    frame?;
                }
                Ok::<(), BoxError>(())
            };
            let mut run = std::pin::pin!(run);
            match tokio::time::timeout_at(deadline, run.as_mut()).await {
                Ok(Ok(())) => bump(&stats.answered),
                Ok(Err(e)) if is_abort(&e) => bump(&stats.aborted),
                Ok(Err(e)) if is_too_large(&e) => {}
                Ok(Err(e)) => {
                    tracing::debug!(error = %e, "mirror failed");
                    bump(&stats.failed);
                }
                Err(_) => {
                    bump(&stats.timed_out);
                    // The copy no longer counts under max_in_flight; what
                    // it still holds is the target's to bound.
                    drop(slot);
                    if !linger.is_zero() {
                        let _ = tokio::time::timeout(linger, run).await;
                    }
                }
            }
        };
        drop(tokio::spawn(task));
        req
    }
}

/// The body length a request declares up front: its `Content-Length`, or
/// an exact size hint.
fn declared_length<B: HttpBody>(req: &Request<B>) -> Option<u64> {
    let declared = req
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<u64>().ok());
    declared.or_else(|| req.body().size_hint().exact())
}

/// Appends [`SHADOW_SUFFIX`] to the host name of the copy's `Host`, or of
/// its URI's authority when it has no `Host` (an HTTP/2 request).
fn shadow_host<T>(req: &mut Request<T>) {
    // Built once, as the header's own bytes, from the borrowed host: no
    // owned copy of the host, and no second copy into the HeaderValue.
    let shadowed = match req.headers().get(header::HOST) {
        Some(h) => h.to_str().ok().and_then(shadowed_host_bytes),
        None => req
            .uri()
            .authority()
            .and_then(|a| shadowed_host_bytes(a.as_str())),
    };
    let Some(shadowed) = shadowed else {
        return;
    };
    if req.uri().authority().is_some() {
        let mut parts = req.uri().clone().into_parts();
        if let Ok(a) = Authority::from_maybe_shared(shadowed.clone()) {
            parts.authority = Some(a);
            if let Ok(uri) = Uri::from_parts(parts) {
                *req.uri_mut() = uri;
            }
        }
    }
    if let Ok(v) = HeaderValue::from_maybe_shared(shadowed) {
        req.headers_mut().insert(header::HOST, v);
    }
}

/// `host` with [`SHADOW_SUFFIX`] after its name and before its port, as
/// Envoy's `shadowAppendedHost` writes it: `a.com` is `a.com-shadow`,
/// `a.com:80` is `a.com-shadow:80` and `[::1]:80` is `[::1]-shadow:80`.
pub fn shadowed_host(host: &str) -> String {
    let (name, port) = split_port(host);
    let mut s = String::with_capacity(host.len() + SHADOW_SUFFIX.len());
    s.push_str(name);
    s.push_str(SHADOW_SUFFIX);
    s.push_str(port);
    s
}

/// [`shadowed_host`] as one buffer for a header value or an authority,
/// or `None` for an empty host, which is left as it is.
fn shadowed_host_bytes(host: &str) -> Option<Bytes> {
    if host.is_empty() {
        return None;
    }
    Some(Bytes::from(shadowed_host(host).into_bytes()))
}

/// `host` split before its `:port`, when it has one.
pub(crate) fn split_port(host: &str) -> (&str, &str) {
    let port_start = match host.rfind(':') {
        // A colon inside brackets belongs to an IPv6 address.
        Some(i) if host[i..].contains(']') => None,
        Some(i) if host.starts_with('[') && !host[..i].ends_with(']') => None,
        // A bare IPv6 address has more than one colon and no port.
        Some(i) if !host.starts_with('[') && host[..i].contains(':') => None,
        Some(i) if host[i + 1..].bytes().all(|b| b.is_ascii_digit()) => Some(i),
        _ => None,
    };
    match port_start {
        Some(i) => host.split_at(i),
        None => (host, ""),
    }
}

/// A place under `max_in_flight`, given back when the mirror ends.
struct Slot(Arc<AtomicUsize>);

impl Slot {
    fn take(count: &Arc<AtomicUsize>, max: usize) -> Option<Slot> {
        // A compare-exchange loop rather than fetch_update, which current
        // stable deprecates and whose replacement the MSRV lacks (#272).
        let mut n = count.load(Ordering::Acquire);
        while n < max {
            match count.compare_exchange_weak(n, n + 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return Some(Slot(Arc::clone(count))),
                Err(now) => n = now,
            }
        }
        None
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Why a mirror's body broke.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Broken {
    /// The primary stopped before the body's end.
    Aborted,
    /// The body passed `max_body_bytes`.
    TooLarge,
    /// Reading the client's body failed.
    Client,
}

impl fmt::Display for Broken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Broken::Aborted => "the primary request ended before its body",
            Broken::TooLarge => "the body is over the mirror's cap",
            Broken::Client => "the client's body failed",
        })
    }
}

impl std::error::Error for Broken {}

fn broken(e: &BoxError) -> Option<Broken> {
    let mut cur: Option<&(dyn std::error::Error + 'static)> = Some(e.as_ref());
    while let Some(err) = cur {
        if let Some(b) = err.downcast_ref::<Broken>() {
            return Some(*b);
        }
        cur = err.source();
    }
    None
}

fn is_abort(e: &BoxError) -> bool {
    matches!(broken(e), Some(Broken::Aborted | Broken::Client))
}

fn is_too_large(e: &BoxError) -> bool {
    broken(e) == Some(Broken::TooLarge)
}

type Queued = Result<Frame<Bytes>, Broken>;

/// The primary's body, passing every frame on and queueing a copy for the
/// mirror while it is mirrored.
pub struct Tee<B> {
    inner: B,
    tx: Option<mpsc::UnboundedSender<Queued>>,
    sent: usize,
    cap: usize,
    stats: Option<Arc<MirrorStats>>,
}

impl<B> Tee<B> {
    /// `body` unchanged, mirrored nowhere.
    pub fn passthrough(body: B) -> Tee<B> {
        Tee {
            inner: body,
            tx: None,
            sent: 0,
            cap: 0,
            stats: None,
        }
    }

    /// Whether a copy of the body is still being queued for a mirror.
    pub fn mirroring(&self) -> bool {
        self.tx.is_some()
    }

    fn copy(&mut self, frame: &Frame<Bytes>) {
        let Some(tx) = &self.tx else { return };
        let queued = if let Some(data) = frame.data_ref() {
            self.sent = self.sent.saturating_add(data.len());
            if self.sent > self.cap {
                let _ = tx.send(Err(Broken::TooLarge));
                if let Some(s) = &self.stats {
                    bump(&s.too_large);
                }
                self.tx = None;
                return;
            }
            Frame::data(data.clone())
        } else if let Some(trailers) = frame.trailers_ref() {
            Frame::trailers(trailers.clone())
        } else {
            return;
        };
        // A mirror that has ended (timed out or failed) drops its end of
        // the queue; stop copying then.
        if tx.send(Ok(queued)).is_err() {
            self.tx = None;
        }
    }

    fn fail(&mut self, why: Broken) {
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(Err(why));
        }
    }
}

impl<B: fmt::Debug> fmt::Debug for Tee<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Tee")
            .field("inner", &self.inner)
            .field("mirroring", &self.mirroring())
            .field("sent", &self.sent)
            .finish_non_exhaustive()
    }
}

impl<B> HttpBody for Tee<B>
where
    B: HttpBody<Data = Bytes> + Unpin,
    B::Error: fmt::Display,
{
    type Data = Bytes;
    type Error = B::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, B::Error>>> {
        let this = self.get_mut();
        let polled = Pin::new(&mut this.inner).poll_frame(cx);
        match &polled {
            Poll::Ready(Some(Ok(frame))) => {
                this.copy(frame);
                if this.inner.is_end_stream() {
                    // The end: dropping the sender ends the copy cleanly.
                    this.tx = None;
                }
            }
            Poll::Ready(Some(Err(e))) => {
                tracing::debug!(error = %e, "mirrored request body failed");
                this.fail(Broken::Client);
            }
            Poll::Ready(None) => this.tx = None,
            Poll::Pending => {}
        }
        polled
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}

impl<B> Drop for Tee<B> {
    fn drop(&mut self) {
        self.fail(Broken::Aborted);
    }
}

/// The mirror's copy of the body, read from the tee's queue.
struct Copied {
    rx: mpsc::UnboundedReceiver<Queued>,
}

impl HttpBody for Copied {
    type Data = Bytes;
    type Error = BoxError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
        self.rx
            .poll_recv(cx)
            .map(|f| f.map(|r| r.map_err(BoxError::from)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::balancer::rng::SplitMix64;
    use http::{HeaderMap, Method, StatusCode};
    use http_body_util::Full;
    use std::sync::Mutex;
    use tokio::sync::Notify;

    /// What a recording target received for one copy.
    #[derive(Debug)]
    struct Seen {
        method: Method,
        uri: Uri,
        headers: HeaderMap,
        body: Result<Bytes, Broken>,
        trailers: Option<HeaderMap>,
    }

    /// How the recording target behaves.
    #[derive(Clone, Copy)]
    enum Behaviour {
        /// Reads the body and answers 200.
        Answer,
        /// Reads the body and fails.
        Fail,
        /// Never answers, without reading the body.
        Stall,
        /// Answers at once, then never ends its body.
        StallBody,
        /// Refuses every copy before it is sent.
        Refuse,
        /// Answers after this long, lingering this long after a timeout.
        Late(Duration, Duration),
    }

    struct Recording {
        behaviour: Behaviour,
        seen: Mutex<Vec<Seen>>,
        done: Notify,
        /// Copies whose future ended, answered or dropped.
        ended: AtomicUsize,
    }

    impl Recording {
        fn new(behaviour: Behaviour) -> Arc<Recording> {
            Arc::new(Recording {
                behaviour,
                seen: Mutex::new(Vec::new()),
                done: Notify::new(),
                ended: AtomicUsize::new(0),
            })
        }
    }

    /// Counts a copy's future as ended when it is dropped, however far it
    /// got.
    struct Ends(Arc<Recording>);

    impl Drop for Ends {
        fn drop(&mut self) {
            self.0.ended.fetch_add(1, Ordering::SeqCst);
        }
    }

    impl MirrorTarget for Arc<Recording> {
        fn linger(&self) -> Duration {
            match self.behaviour {
                Behaviour::Late(_, linger) => linger,
                _ => Duration::ZERO,
            }
        }

        fn reserve(&self, _: &HeaderMap) -> Result<Reserved, Refused> {
            let me = Arc::clone(self);
            if let Behaviour::Refuse = me.behaviour {
                return Err(Refused);
            }
            Ok(Box::new(move |req| {
                Box::pin(async move {
                    let _ends = Ends(Arc::clone(&me));
                    match me.behaviour {
                        Behaviour::Stall => std::future::pending().await,
                        Behaviour::StallBody => {
                            return Ok(Response::new(Never.boxed()));
                        }
                        Behaviour::Late(after, _) => tokio::time::sleep(after).await,
                        Behaviour::Answer | Behaviour::Fail | Behaviour::Refuse => {}
                    }
                    let (parts, mut body) = req.into_parts();
                    let mut data = Vec::new();
                    let mut trailers = None;
                    let mut failure = None;
                    while let Some(frame) = body.frame().await {
                        match frame {
                            Ok(f) => match f.into_data() {
                                Ok(d) => data.extend_from_slice(&d),
                                Err(f) => trailers = f.into_trailers().ok(),
                            },
                            Err(e) => {
                                failure = Some(broken(&e).expect("a mirror body error"));
                                break;
                            }
                        }
                    }
                    me.seen.lock().unwrap().push(Seen {
                        method: parts.method,
                        uri: parts.uri,
                        headers: parts.headers,
                        body: failure.map_or(Ok(Bytes::from(data)), Err),
                        trailers,
                    });
                    me.done.notify_one();
                    if let Some(f) = failure {
                        return Err(f.into());
                    }
                    match me.behaviour {
                        Behaviour::Fail => Err("shadow refused".into()),
                        _ => {
                            let mut resp = Response::new(edgefront_core::body::full("ignored"));
                            *resp.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
                            Ok(resp)
                        }
                    }
                })
            }))
        }
    }

    /// A body that never yields a frame.
    struct Never;

    impl HttpBody for Never {
        type Data = Bytes;
        type Error = BoxError;

        fn poll_frame(
            self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
            Poll::Pending
        }
    }

    fn mirror(policy: MirrorPolicy, target: Arc<Recording>) -> Mirror {
        Mirror::new(policy, Arc::new(target), Arc::new(SplitMix64::new(7))).unwrap()
    }

    async fn read<B>(body: B) -> Bytes
    where
        B: HttpBody<Data = Bytes>,
        B::Error: fmt::Debug,
    {
        body.collect().await.unwrap().to_bytes()
    }

    async fn settled(m: &Mirror) {
        for _ in 0..10_000 {
            if m.in_flight() == 0 {
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("mirrors still running: {m:?}");
    }

    fn get(host: &str) -> Request<Full<Bytes>> {
        Request::builder()
            .method(Method::GET)
            .uri("/a?b=c")
            .header(header::HOST, host)
            .header("x-one", "1")
            .body(Full::new(Bytes::new()))
            .unwrap()
    }

    #[test]
    fn shadowed_hosts() {
        for (host, want) in [
            ("a.com", "a.com-shadow"),
            ("a.com:80", "a.com-shadow:80"),
            ("10.0.0.1", "10.0.0.1-shadow"),
            ("10.0.0.1:8080", "10.0.0.1-shadow:8080"),
            ("[::1]", "[::1]-shadow"),
            ("[::1]:443", "[::1]-shadow:443"),
            ("[fe80::1:2]:443", "[fe80::1:2]-shadow:443"),
            ("::1", "::1-shadow"),
            ("a.com:", "a.com-shadow:"),
            ("a.com:x", "a.com:x-shadow"),
        ] {
            assert_eq!(shadowed_host(host), want, "{host}");
        }
    }

    #[test]
    fn policies_are_validated() {
        assert!(MirrorPolicy::default().validate().is_ok());
        let bad = [
            MirrorPolicy {
                sample_per_million: MILLION + 1,
                ..MirrorPolicy::default()
            },
            MirrorPolicy {
                timeout: Duration::ZERO,
                ..MirrorPolicy::default()
            },
            MirrorPolicy {
                max_in_flight: 0,
                ..MirrorPolicy::default()
            },
        ];
        for p in bad {
            let target: Arc<dyn MirrorTarget> = Arc::new(Recording::new(Behaviour::Answer));
            let err = Mirror::new(p.clone(), target, Arc::new(SplitMix64::new(1))).unwrap_err();
            assert!(err.contains("mirror"), "{err}");
        }
    }

    #[test]
    fn sampling_holds_its_share() {
        for (per_million, want) in [
            (0, 0.0),
            (MILLION, 1.0),
            (10_000, 0.01),
            (250_000, 0.25),
            (500_000, 0.5),
            (999_000, 0.999),
        ] {
            let m = mirror(
                MirrorPolicy {
                    sample_per_million: per_million,
                    ..MirrorPolicy::default()
                },
                Recording::new(Behaviour::Answer),
            );
            let n = 100_000;
            let hits = (0..n).filter(|_| m.sampled()).count();
            let share = hits as f64 / n as f64;
            assert!(
                (share - want).abs() <= 0.01,
                "{per_million} per million sampled {share}"
            );
        }
    }

    #[derive(Debug)]
    struct Counting(std::sync::atomic::AtomicUsize);

    impl Rng for Counting {
        fn below(&self, n: usize) -> usize {
            self.0.fetch_add(1, Ordering::Relaxed);
            n - 1
        }
    }

    #[test]
    fn all_or_nothing_takes_no_draw() {
        for per_million in [0, MILLION] {
            let rng = Arc::new(Counting(AtomicUsize::new(0)));
            let target: Arc<dyn MirrorTarget> = Arc::new(Recording::new(Behaviour::Answer));
            let m = Mirror::new(
                MirrorPolicy {
                    sample_per_million: per_million,
                    ..MirrorPolicy::default()
                },
                target,
                rng.clone(),
            )
            .unwrap();
            for _ in 0..100 {
                m.sampled();
            }
            assert_eq!(rng.0.load(Ordering::Relaxed), 0);
        }
    }

    #[tokio::test]
    async fn a_mirror_gets_the_request_with_a_shadow_host() {
        let rec = Recording::new(Behaviour::Answer);
        let m = mirror(MirrorPolicy::default(), Arc::clone(&rec));
        let out = m.tee(get("api.example.com:8080"));
        assert!(!out.body().mirroring(), "an empty body has nothing to copy");
        assert_eq!(out.headers()[header::HOST], "api.example.com:8080");
        assert_eq!(read(out.into_body()).await, "");
        rec.done.notified().await;
        settled(&m).await;
        let seen = rec.seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].method, Method::GET);
        assert_eq!(seen[0].uri, "/a?b=c");
        assert_eq!(seen[0].headers[header::HOST], "api.example.com-shadow:8080");
        assert_eq!(seen[0].headers["x-one"], "1");
        assert_eq!(seen[0].body.as_ref().unwrap(), "");
        // The shadow's 500 is an answer like any other.
        assert_eq!(
            m.stats().counts(),
            MirrorCounts {
                started: 1,
                answered: 1,
                ..MirrorCounts::default()
            }
        );
    }

    #[tokio::test]
    async fn the_suffix_can_be_turned_off_and_h2_authorities_get_it() {
        let rec = Recording::new(Behaviour::Answer);
        let m = mirror(
            MirrorPolicy {
                shadow_host_suffix: false,
                ..MirrorPolicy::default()
            },
            Arc::clone(&rec),
        );
        let _ = read(m.tee(get("a.com")).into_body()).await;
        rec.done.notified().await;

        let m2 = mirror(MirrorPolicy::default(), Arc::clone(&rec));
        let h2 = Request::builder()
            .uri("https://b.com:8443/x")
            .version(http::Version::HTTP_2)
            .body(Full::new(Bytes::new()))
            .unwrap();
        let _ = read(m2.tee(h2).into_body()).await;
        rec.done.notified().await;
        let seen = rec.seen.lock().unwrap();
        assert_eq!(seen[0].headers[header::HOST], "a.com");
        assert_eq!(seen[1].uri, "https://b.com-shadow:8443/x");
        assert_eq!(seen[1].headers[header::HOST], "b.com-shadow:8443");
    }

    /// A streamed body fed by the test, with trailers at the end.
    fn streamed() -> (
        mpsc::UnboundedSender<Result<Frame<Bytes>, BoxError>>,
        Request<Body>,
    ) {
        let (tx, rx) = mpsc::unbounded_channel();
        let body = Fed { rx }.boxed();
        let req = Request::builder()
            .method(Method::POST)
            .uri("/upload")
            .header(header::HOST, "a.com")
            .header(header::TRANSFER_ENCODING, "chunked")
            .body(body)
            .unwrap();
        (tx, req)
    }

    struct Fed {
        rx: mpsc::UnboundedReceiver<Result<Frame<Bytes>, BoxError>>,
    }

    impl HttpBody for Fed {
        type Data = Bytes;
        type Error = BoxError;

        fn poll_frame(
            mut self: Pin<&mut Self>,
            cx: &mut Context<'_>,
        ) -> Poll<Option<Result<Frame<Bytes>, BoxError>>> {
            self.rx.poll_recv(cx)
        }
    }

    #[tokio::test]
    async fn the_body_and_trailers_are_teed_frame_by_frame() {
        let rec = Recording::new(Behaviour::Answer);
        let m = mirror(MirrorPolicy::default(), Arc::clone(&rec));
        let (tx, req) = streamed();
        let out = m.tee(req);
        assert!(out.body().mirroring());
        let mut body = out.into_body();
        let mut primary = Vec::new();
        for chunk in ["one ", "two ", "three"] {
            tx.send(Ok(Frame::data(Bytes::from(chunk)))).unwrap();
            let f = body.frame().await.unwrap().unwrap();
            primary.extend_from_slice(f.data_ref().unwrap());
        }
        let mut trailers = HeaderMap::new();
        trailers.insert("x-sum", HeaderValue::from_static("42"));
        tx.send(Ok(Frame::trailers(trailers.clone()))).unwrap();
        drop(tx);
        let f = body.frame().await.unwrap().unwrap();
        assert_eq!(f.trailers_ref(), Some(&trailers));
        assert!(body.frame().await.is_none());
        assert_eq!(primary, b"one two three");
        drop(body);

        rec.done.notified().await;
        settled(&m).await;
        let seen = rec.seen.lock().unwrap();
        assert_eq!(seen[0].method, Method::POST);
        assert_eq!(seen[0].headers[header::TRANSFER_ENCODING], "chunked");
        assert_eq!(seen[0].body.as_ref().unwrap(), "one two three");
        assert_eq!(seen[0].trailers.as_ref(), Some(&trailers));
        assert_eq!(m.stats().counts().answered, 1);
    }

    #[tokio::test]
    async fn a_body_over_the_cap_aborts_the_mirror_not_the_primary() {
        let rec = Recording::new(Behaviour::Answer);
        let m = mirror(
            MirrorPolicy {
                max_body_bytes: 10,
                ..MirrorPolicy::default()
            },
            Arc::clone(&rec),
        );
        let (tx, req) = streamed();
        let out = m.tee(req);
        for chunk in ["0123456789", "abc"] {
            tx.send(Ok(Frame::data(Bytes::from(chunk)))).unwrap();
        }
        drop(tx);
        // Exactly the cap was still mirrored; one byte past it was not.
        assert_eq!(read(out.into_body()).await, "0123456789abc");
        rec.done.notified().await;
        settled(&m).await;
        assert_eq!(
            rec.seen.lock().unwrap()[0].body.as_ref().unwrap_err(),
            &Broken::TooLarge
        );
        let c = m.stats().counts();
        assert_eq!((c.started, c.too_large, c.failed, c.answered), (1, 1, 0, 0));

        // A body of exactly the cap is mirrored whole.
        let (tx, req) = streamed();
        let out = m.tee(req);
        tx.send(Ok(Frame::data(Bytes::from("0123456789")))).unwrap();
        drop(tx);
        assert_eq!(read(out.into_body()).await, "0123456789");
        rec.done.notified().await;
        settled(&m).await;
        assert_eq!(
            rec.seen.lock().unwrap()[1].body.as_ref().unwrap(),
            "0123456789"
        );
    }

    #[tokio::test]
    async fn a_declared_length_over_the_cap_is_never_mirrored() {
        let rec = Recording::new(Behaviour::Answer);
        let m = mirror(
            MirrorPolicy {
                max_body_bytes: 4,
                ..MirrorPolicy::default()
            },
            Arc::clone(&rec),
        );
        let by_header = Request::builder()
            .method(Method::PUT)
            .header(header::CONTENT_LENGTH, "5")
            .body(Full::new(Bytes::from("hello")))
            .unwrap();
        let out = m.tee(by_header);
        assert!(!out.body().mirroring());
        assert_eq!(read(out.into_body()).await, "hello");
        // No header, but the body's exact size is known.
        let by_hint = Request::new(Full::new(Bytes::from("hello")));
        assert_eq!(read(m.tee(by_hint).into_body()).await, "hello");
        assert_eq!(
            m.stats().counts(),
            MirrorCounts {
                too_large: 2,
                ..MirrorCounts::default()
            }
        );
        assert!(rec.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_primary_that_stops_early_aborts_the_mirror() {
        let rec = Recording::new(Behaviour::Answer);
        let m = mirror(MirrorPolicy::default(), Arc::clone(&rec));
        let (tx, req) = streamed();
        let mut body = m.tee(req).into_body();
        tx.send(Ok(Frame::data(Bytes::from("part")))).unwrap();
        body.frame().await.unwrap().unwrap();
        drop(body);
        rec.done.notified().await;
        settled(&m).await;
        assert_eq!(
            rec.seen.lock().unwrap()[0].body.as_ref().unwrap_err(),
            &Broken::Aborted
        );
        assert_eq!(m.stats().counts().aborted, 1);

        // A client body that fails breaks the mirror's body too.
        let (tx, req) = streamed();
        let mut body = m.tee(req).into_body();
        tx.send(Err("reset".into())).unwrap();
        assert!(body.frame().await.unwrap().is_err());
        rec.done.notified().await;
        settled(&m).await;
        assert_eq!(
            rec.seen.lock().unwrap()[1].body.as_ref().unwrap_err(),
            &Broken::Client
        );
        assert_eq!(m.stats().counts().aborted, 2);
    }

    #[tokio::test]
    async fn a_failing_shadow_is_counted_and_nothing_else() {
        let rec = Recording::new(Behaviour::Fail);
        let m = mirror(MirrorPolicy::default(), Arc::clone(&rec));
        assert_eq!(read(m.tee(get("a.com")).into_body()).await, "");
        rec.done.notified().await;
        settled(&m).await;
        let c = m.stats().counts();
        assert_eq!((c.started, c.failed, c.answered), (1, 1, 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_stalled_shadow_never_delays_the_primary() {
        for behaviour in [Behaviour::Stall, Behaviour::StallBody] {
            let rec = Recording::new(behaviour);
            let timeout = Duration::from_secs(2);
            let m = mirror(
                MirrorPolicy {
                    timeout,
                    max_body_bytes: 1 << 20,
                    ..MirrorPolicy::default()
                },
                Arc::clone(&rec),
            );
            let started = tokio::time::Instant::now();
            let (tx, req) = streamed();
            let mut body = m.tee(req).into_body();
            // The shadow reads nothing, yet a whole megabyte goes through
            // the primary without waiting.
            let chunk = Bytes::from(vec![7u8; 16 << 10]);
            let mut total = 0;
            for _ in 0..64 {
                tx.send(Ok(Frame::data(chunk.clone()))).unwrap();
                total += body
                    .frame()
                    .await
                    .unwrap()
                    .unwrap()
                    .data_ref()
                    .unwrap()
                    .len();
            }
            drop(tx);
            assert!(body.frame().await.is_none());
            assert_eq!(total, 1 << 20);
            // No time passed on the primary's side: it never waited.
            assert_eq!(started.elapsed(), Duration::ZERO);
            assert_eq!(m.in_flight(), 1);

            tokio::time::sleep(timeout + Duration::from_millis(1)).await;
            settled(&m).await;
            let c = m.stats().counts();
            assert_eq!((c.started, c.timed_out, c.answered), (1, 1, 0));
        }
    }

    #[tokio::test(start_paused = true)]
    async fn at_most_max_in_flight_mirrors_run() {
        let rec = Recording::new(Behaviour::Stall);
        let m = mirror(
            MirrorPolicy {
                max_in_flight: 2,
                timeout: Duration::from_secs(1),
                ..MirrorPolicy::default()
            },
            Arc::clone(&rec),
        );
        for _ in 0..5 {
            assert_eq!(read(m.tee(get("a.com")).into_body()).await, "");
        }
        assert_eq!(m.in_flight(), 2);
        let c = m.stats().counts();
        assert_eq!((c.started, c.overflow), (2, 3));
        // When they time out their places are free again.
        tokio::time::sleep(Duration::from_millis(1001)).await;
        settled(&m).await;
        let _ = read(m.tee(get("a.com")).into_body()).await;
        assert_eq!(m.in_flight(), 1);
        let c = m.stats().counts();
        assert_eq!((c.started, c.overflow, c.timed_out), (3, 3, 2));
    }

    /// A copy the target refuses is never started: the primary passes
    /// through untouched, nothing waits on its body and its place under
    /// `max_in_flight` is free again at once.
    #[tokio::test]
    async fn a_refused_copy_is_counted_and_the_primary_passes_through() {
        let rec = Recording::new(Behaviour::Refuse);
        let m = mirror(
            MirrorPolicy {
                max_in_flight: 1,
                ..MirrorPolicy::default()
            },
            Arc::clone(&rec),
        );
        for _ in 0..3 {
            let (tx, req) = streamed();
            let mut body = m.tee(req).into_body();
            assert!(!body.mirroring());
            assert_eq!(m.in_flight(), 0);
            tx.send(Ok(Frame::data(Bytes::from_static(b"abc"))))
                .unwrap();
            drop(tx);
            let frame = body.frame().await.unwrap().unwrap();
            assert_eq!(frame.into_data().unwrap(), "abc");
            assert!(body.frame().await.is_none());
        }
        let c = m.stats().counts();
        assert_eq!((c.refused, c.started, c.overflow), (3, 0, 0), "{c:?}");
        assert_eq!(rec.ended.load(Ordering::SeqCst), 0);
    }

    /// A copy past its deadline counts as timed out and frees its place
    /// at the deadline; a target that lingers keeps it running for its
    /// late answer, and one whose answer is later still is dropped when
    /// the linger ends.
    #[tokio::test(start_paused = true)]
    async fn a_lingering_target_keeps_a_late_copy_past_its_deadline() {
        let timeout = Duration::from_millis(250);
        let policy = MirrorPolicy {
            timeout,
            max_in_flight: 1,
            ..MirrorPolicy::default()
        };
        // Answers after 1 s, lingering 5 s: the copy is answered late.
        let rec = Recording::new(Behaviour::Late(
            Duration::from_secs(1),
            Duration::from_secs(5),
        ));
        let m = mirror(policy.clone(), Arc::clone(&rec));
        let _ = read(m.tee(get("a.com")).into_body()).await;
        tokio::time::sleep(timeout + Duration::from_millis(1)).await;
        settled(&m).await;
        assert_eq!(m.stats().counts().timed_out, 1);
        // Its place is free, though the copy still runs.
        let _ = read(m.tee(get("b.com")).into_body()).await;
        assert_eq!(m.stats().counts().started, 2);
        assert_eq!(rec.ended.load(Ordering::SeqCst), 0);
        tokio::time::sleep(Duration::from_millis(800)).await;
        // The first copy got its answer at 1 s and ended then.
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
        assert_eq!(rec.ended.load(Ordering::SeqCst), 1);
        assert_eq!(rec.seen.lock().unwrap().len(), 1);
        let c = m.stats().counts();
        assert_eq!((c.timed_out, c.answered), (2, 0), "{c:?}");

        // Answers after 10 s, lingering 2 s: dropped at 2.25 s.
        let rec = Recording::new(Behaviour::Late(
            Duration::from_secs(10),
            Duration::from_secs(2),
        ));
        let m = mirror(policy.clone(), Arc::clone(&rec));
        let _ = read(m.tee(get("a.com")).into_body()).await;
        tokio::time::sleep(Duration::from_millis(2_240)).await;
        assert_eq!(rec.ended.load(Ordering::SeqCst), 0);
        tokio::time::sleep(Duration::from_millis(20)).await;
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
        assert_eq!(rec.ended.load(Ordering::SeqCst), 1);
        assert!(rec.seen.lock().unwrap().is_empty());

        // A target that does not linger drops the copy at the deadline.
        let rec = Recording::new(Behaviour::Stall);
        let m = mirror(policy, Arc::clone(&rec));
        let _ = read(m.tee(get("a.com")).into_body()).await;
        tokio::time::sleep(timeout + Duration::from_millis(1)).await;
        settled(&m).await;
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
        assert_eq!(rec.ended.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_retargeted_mirror_shares_its_places_and_counts() {
        let stalled = Recording::new(Behaviour::Stall);
        let m = mirror(
            MirrorPolicy {
                max_in_flight: 2,
                timeout: Duration::from_secs(5),
                ..MirrorPolicy::default()
            },
            Arc::clone(&stalled),
        );
        let _ = read(m.tee(get("a.com")).into_body()).await;
        let answering = Recording::new(Behaviour::Answer);
        let moved = m.retarget(Arc::new(Arc::clone(&answering)));
        assert_eq!(moved.policy(), m.policy());
        // The stalled copy still holds one of the two places.
        assert_eq!(moved.in_flight(), 1);
        let _ = read(moved.tee(get("b.com")).into_body()).await;
        answering.done.notified().await;
        settled_to(&moved, 1).await;
        // The new copy went to the new target; the counts are one set.
        {
            let seen = answering.seen.lock().unwrap();
            assert_eq!(seen.len(), 1);
            assert_eq!(seen[0].headers[header::HOST], "b.com-shadow");
        }
        let c = m.stats().counts();
        assert_eq!((c.started, c.answered), (2, 1));
        assert_eq!(moved.stats().counts(), c);
        let _ = read(moved.tee(get("c.com")).into_body()).await;
        let _ = read(m.tee(get("d.com")).into_body()).await;
        assert_eq!(m.stats().counts().overflow, 1);
    }

    async fn settled_to(m: &Mirror, n: usize) {
        for _ in 0..10_000 {
            if m.in_flight() == n {
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("mirrors still running: {m:?}");
    }

    #[tokio::test]
    async fn unsampled_requests_pass_through_untouched() {
        let rec = Recording::new(Behaviour::Answer);
        let m = mirror(
            MirrorPolicy {
                sample_per_million: 0,
                ..MirrorPolicy::default()
            },
            Arc::clone(&rec),
        );
        let out = m.tee(get("a.com"));
        assert!(!out.body().mirroring());
        assert_eq!(read(out.into_body()).await, "");
        assert_eq!(m.stats().counts().sampled_out, 1);
        assert_eq!(m.in_flight(), 0);
        assert!(rec.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn sampling_first_then_teeing_is_the_same_as_teeing() {
        // The same seed, the same draws: asking `sample` and then
        // `tee_sampled` mirrors exactly the requests `tee` does, with the
        // same counts, and `tee_sampled` draws nothing of its own.
        let policy = MirrorPolicy {
            sample_per_million: 300_000,
            ..MirrorPolicy::default()
        };
        let whole = mirror(policy.clone(), Recording::new(Behaviour::Answer));
        let split = mirror(policy, Recording::new(Behaviour::Answer));
        for i in 0..400 {
            drop(whole.tee(get("a.com")));
            if split.sample() {
                drop(split.tee_sampled(get("a.com")));
            }
            let (w, s) = (whole.stats().counts(), split.stats().counts());
            assert_eq!(w.started, s.started, "request {i}");
        }
        let (w, s) = (whole.stats().counts(), split.stats().counts());
        assert_eq!(w.sampled_out, s.sampled_out);
        assert_eq!(w.started, s.started);
        assert!(w.started > 80 && w.started < 160, "{w:?}");
        assert_eq!(w.started + w.sampled_out, 400);

        // Nothing is drawn for a request already in the sample, even at a
        // share of zero.
        let rec = Recording::new(Behaviour::Answer);
        let none = mirror(
            MirrorPolicy {
                sample_per_million: 0,
                ..MirrorPolicy::default()
            },
            Arc::clone(&rec),
        );
        assert!(!none.sample());
        let _ = read(none.tee_sampled(get("a.com")).into_body()).await;
        rec.done.notified().await;
        settled(&none).await;
        let c = none.stats().counts();
        assert_eq!((c.sampled_out, c.started, c.answered), (1, 1, 1));
        assert_eq!(
            rec.seen.lock().unwrap()[0].headers[header::HOST],
            "a.com-shadow"
        );
    }

    #[test]
    fn shadow_hosts_on_requests() {
        let host = |h: &[u8]| {
            let mut req = Request::builder().uri("/x").body(()).unwrap();
            req.headers_mut()
                .insert(header::HOST, HeaderValue::from_bytes(h).unwrap());
            shadow_host(&mut req);
            (
                req.headers()[header::HOST].as_bytes().to_vec(),
                req.uri().clone(),
            )
        };
        assert_eq!(host(b"a.com:80").0, b"a.com-shadow:80");
        assert_eq!(host(b"[::1]:80").0, b"[::1]-shadow:80");
        // An empty Host, or one that is not text, is left as it came.
        assert_eq!(host(b"").0, b"");
        assert_eq!(host(b"caf\xe9.com").0, b"caf\xe9.com");
        assert_eq!(host(b"a.com").1, "/x", "an origin-form URI stays");

        // With no Host, the authority gets the suffix and becomes the Host;
        // with both, both get it.
        for (uri, with_host) in [("https://[::1]:8443/x", false), ("http://b.com/y", true)] {
            let mut req = Request::builder().uri(uri).body(()).unwrap();
            if with_host {
                req.headers_mut()
                    .insert(header::HOST, HeaderValue::from_static("b.com"));
            }
            shadow_host(&mut req);
            let want = if with_host {
                ("http://b.com-shadow/y", "b.com-shadow")
            } else {
                ("https://[::1]-shadow:8443/x", "[::1]-shadow:8443")
            };
            assert_eq!(req.uri(), want.0);
            assert_eq!(req.headers()[header::HOST], want.1);
        }
        let mut no_host = Request::builder().uri("/x").body(()).unwrap();
        shadow_host(&mut no_host);
        assert!(no_host.headers().get(header::HOST).is_none());
    }

    /// Records the thread each copy ran on and the body it got.
    #[derive(Default)]
    struct WhereRan {
        ran_on: Mutex<Option<String>>,
        body: Mutex<Option<Bytes>>,
    }

    impl MirrorTarget for Arc<WhereRan> {
        fn reserve(&self, _: &HeaderMap) -> Result<Reserved, Refused> {
            let me = Arc::clone(self);
            Ok(Box::new(move |req| {
                Box::pin(async move {
                    let body = req.into_body().collect().await?.to_bytes();
                    *me.ran_on.lock().unwrap() = std::thread::current().name().map(str::to_owned);
                    *me.body.lock().unwrap() = Some(body);
                    Ok(Response::new(edgefront_core::body::empty()))
                })
            }))
        }
    }

    /// A copy runs as a task of the runtime that teed its request, on the
    /// primaries' workers: no thread of its own and no hand-over (#98).
    #[test]
    fn a_copy_runs_on_the_runtime_that_teed_it() {
        let primaries = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("primaries-test")
            .enable_all()
            .build()
            .unwrap();
        let target = Arc::new(WhereRan::default());
        let m = Arc::new(
            Mirror::new(
                MirrorPolicy::default(),
                Arc::new(Arc::clone(&target)),
                Arc::new(SplitMix64::new(7)),
            )
            .unwrap(),
        );
        let teeing = Arc::clone(&m);
        primaries.block_on(async move {
            tokio::spawn(async move {
                let mut req = get("a.com");
                *req.body_mut() = Full::new(Bytes::from_static(b"abc"));
                let out = teeing.tee(req);
                assert!(out.body().mirroring());
                assert_eq!(read(out.into_body()).await, "abc");
                settled(&teeing).await;
            })
            .await
            .unwrap();
        });
        assert_eq!(
            target.ran_on.lock().unwrap().as_deref(),
            Some("primaries-test")
        );
        assert_eq!(target.body.lock().unwrap().as_deref(), Some(&b"abc"[..]));
        assert_eq!(
            m.stats().counts(),
            MirrorCounts {
                started: 1,
                answered: 1,
                ..MirrorCounts::default()
            }
        );
    }

    /// Records the headers it is asked to take room for, and whether it
    /// was then handed a copy, refusing every second request.
    #[derive(Default)]
    struct Reserving {
        asked: Mutex<Vec<HeaderMap>>,
        sent: Mutex<Vec<HeaderMap>>,
    }

    impl MirrorTarget for Arc<Reserving> {
        fn reserve(&self, headers: &HeaderMap) -> Result<Reserved, Refused> {
            let mut asked = self.asked.lock().unwrap();
            asked.push(headers.clone());
            if asked.len().is_multiple_of(2) {
                return Err(Refused);
            }
            let me = Arc::clone(self);
            Ok(Box::new(move |req| {
                me.sent.lock().unwrap().push(req.headers().clone());
                Box::pin(async { Ok(Response::new(edgefront_core::body::empty())) })
            }))
        }
    }

    /// The target is asked for room with the primary's headers, before
    /// the shadow suffix, once the request is sampled and has a place
    /// under `max_in_flight`; only a copy it took room for is built and
    /// handed to it, with the suffix.
    #[tokio::test]
    async fn the_target_takes_room_before_the_copy_is_built() {
        let target = Arc::new(Reserving::default());
        let m = Mirror::new(
            MirrorPolicy {
                sample_per_million: MILLION / 2,
                ..MirrorPolicy::default()
            },
            Arc::new(Arc::clone(&target)),
            Arc::new(SplitMix64::new(11)),
        )
        .unwrap();
        for _ in 0..40 {
            let _ = read(m.tee(get("a.com")).into_body()).await;
        }
        settled(&m).await;
        let c = m.stats().counts();
        let asked = target.asked.lock().unwrap();
        let sent = target.sent.lock().unwrap();
        assert_eq!(asked.len() as u64, 40 - c.sampled_out, "{c:?}");
        assert!(asked.iter().all(|h| h[header::HOST] == "a.com"));
        assert_eq!(c.refused as usize, asked.len() / 2, "{c:?}");
        assert_eq!(c.started as usize, sent.len(), "{c:?}");
        assert_eq!(c.answered, c.started, "{c:?}");
        assert_eq!(sent.len(), asked.len() - asked.len() / 2);
        assert!(sent.iter().all(|h| h[header::HOST] == "a.com-shadow"));
    }
}
