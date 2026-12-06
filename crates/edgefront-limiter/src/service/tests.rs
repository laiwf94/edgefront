use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use edgefront_core::tls::{ClientIdentity, TlsInfo};
use http::{Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::body::{Body as _, Frame};
use prost::Message;
use tokio::sync::Notify;

use super::proto::envoy::extensions::common::ratelimit::v3::{
    RateLimitDescriptor, rate_limit_descriptor,
};
use super::proto::envoy::service::ratelimit::v3::rate_limit_response::Code;
use super::proto::envoy::service::ratelimit::v3::{RateLimitRequest, RateLimitResponse};
use super::rls::{RateLimitService, SHOULD_RATE_LIMIT};
use super::*;
use crate::descriptor::{DescriptorConfig, DescriptorLimiter};

const CONFIG: &str = "
domain: edge
descriptors:
  - key: path
    value: /login
    rate_limit: {unit: hour, requests_per_unit: 1}
";

fn rls() -> RateLimitService {
    let cfg = DescriptorConfig::load(&[("edge.yaml", CONFIG)], false).unwrap();
    RateLimitService::new(Arc::new(DescriptorLimiter::new(cfg, 1 << 10)))
        .with_clock(|| 1_700_000_000)
}

fn server(options: ServiceOptions) -> DecisionServer {
    DecisionServer::new(options).with_frontend(rls())
}

fn login(domain: &str) -> RateLimitRequest {
    RateLimitRequest {
        domain: domain.into(),
        descriptors: vec![RateLimitDescriptor {
            entries: vec![rate_limit_descriptor::Entry {
                key: "path".into(),
                value: "/login".into(),
            }],
            ..RateLimitDescriptor::default()
        }],
        hits_addend: 0,
    }
}

/// A gRPC length-prefixed message.
fn framed(payload: &[u8]) -> Bytes {
    let mut out = vec![0];
    out.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_be_bytes());
    out.extend_from_slice(payload);
    out.into()
}

fn grpc_request<B>(path: &str, body: B) -> Request<B> {
    Request::post(path)
        .header("content-type", "application/grpc")
        .header("te", "trailers")
        .body(body)
        .unwrap()
}

fn get(path: &str) -> Request<Full<Bytes>> {
    Request::get(path).body(Full::default()).unwrap()
}

/// The response's gRPC status code and message, from its headers (a
/// trailers-only answer) or its trailers, and its body.
async fn grpc_parts(r: Response<Body>) -> (i32, String, Bytes) {
    let (parts, body) = r.into_parts();
    let collected = body.collect().await.unwrap();
    let trailers = collected.trailers().cloned().unwrap_or_default();
    let get = |k: &str| {
        trailers
            .get(k)
            .or_else(|| parts.headers.get(k))
            .map(|v| v.to_str().unwrap().to_owned())
    };
    let code = get("grpc-status").unwrap().parse().unwrap();
    let message = percent_decoded(&get("grpc-message").unwrap_or_default());
    (code, message, collected.to_bytes())
}

/// A `grpc-message` as sent, percent-encoded, decoded.
fn percent_decoded(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap()
}

async fn text_of(r: Response<Body>) -> String {
    String::from_utf8(r.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap()
}

/// The value of every series of the exposition.
fn series(s: &DecisionServer) -> HashMap<String, f64> {
    s.registry()
        .render()
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let (k, v) = l.rsplit_once(' ').unwrap();
            (k.to_owned(), v.parse().unwrap())
        })
        .collect()
}

fn requests(s: &DecisionServer, frontend: &str, outcome: &str) -> f64 {
    series(s)[&format!(
        "edgefront_decision_requests_total{{frontend=\"{frontend}\",outcome=\"{outcome}\"}}"
    )]
}

#[tokio::test]
async fn should_rate_limit_is_served_and_counted_by_outcome() {
    let s = server(ServiceOptions::default());
    let call = || {
        grpc_request(
            SHOULD_RATE_LIMIT,
            Full::new(framed(&login("edge").encode_to_vec())),
        )
    };
    for want in [Code::Ok, Code::OverLimit] {
        let (code, _, body) = grpc_parts(s.handle(call()).await).await;
        assert_eq!(code, 0);
        let r = RateLimitResponse::decode(&body[5..]).unwrap();
        assert_eq!(r.overall_code, i32::from(want));
    }
    let (code, message, _) = grpc_parts(
        s.handle(grpc_request(
            SHOULD_RATE_LIMIT,
            Full::new(framed(&login("").encode_to_vec())),
        ))
        .await,
    )
    .await;
    assert_eq!(code, tonic::Code::InvalidArgument as i32);
    assert_eq!(message, "rate limit domain must not be empty");
    // Not a message at all.
    let (code, _, _) = grpc_parts(
        s.handle(grpc_request(
            SHOULD_RATE_LIMIT,
            Full::new(framed(&[0xff; 7])),
        ))
        .await,
    )
    .await;
    assert_ne!(code, 0);
    // A path under the prefix that is no method.
    let (code, _, _) = grpc_parts(
        s.handle(grpc_request(
            "/envoy.service.ratelimit.v3.RateLimitService/Other",
            Full::new(Bytes::new()),
        ))
        .await,
    )
    .await;
    assert_eq!(code, tonic::Code::Unimplemented as i32);

    assert_eq!(requests(&s, "rls", "ok"), 1.0);
    assert_eq!(requests(&s, "rls", "over_limit"), 1.0);
    assert_eq!(requests(&s, "rls", "invalid"), 3.0);
    for o in ["error", "refused", "denied"] {
        assert_eq!(requests(&s, "rls", o), 0.0, "{o}");
    }
    let all = series(&s);
    assert_eq!(
        all["edgefront_decision_duration_seconds_count{frontend=\"rls\"}"],
        5.0
    );
    assert_eq!(all["edgefront_decision_in_flight"], 0.0);
    assert_eq!(all["edgefront_decision_queued"], 0.0);
    assert_eq!(s.in_flight(), 0);
}

#[tokio::test]
async fn health_and_metrics_are_answered_by_the_server() {
    let s = server(ServiceOptions::default());
    let r = s.handle(get(HEALTH_PATH)).await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(text_of(r).await, "OK\n");
    let head = Request::head(HEALTH_PATH)
        .body(Full::<Bytes>::default())
        .unwrap();
    assert_eq!(s.handle(head).await.status(), StatusCode::OK);

    let r = s.handle(get(METRICS_PATH)).await;
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.headers()["content-type"], CONTENT_TYPE);
    let body = text_of(r).await;
    for family in [
        "# TYPE edgefront_decision_requests_total counter",
        "# TYPE edgefront_decision_duration_seconds histogram",
        "# TYPE edgefront_decision_in_flight gauge",
        "# TYPE edgefront_decision_queued gauge",
        "# TYPE edgefront_decision_connections_total counter",
        "edgefront_decision_requests_total{frontend=\"rls\",outcome=\"denied\"} 0",
    ] {
        assert!(body.contains(family), "{family} missing from\n{body}");
    }
    // Health checks and scrapes are not decisions.
    assert!(!body.contains("outcome=\"ok\"} 1"));

    // Anything else: 404, or UNIMPLEMENTED for a gRPC call.
    let r = s.handle(get("/v2/elsewhere")).await;
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
    let post = Request::post(HEALTH_PATH)
        .body(Full::<Bytes>::default())
        .unwrap();
    assert_eq!(s.handle(post).await.status(), StatusCode::NOT_FOUND);
    let (code, message, _) = grpc_parts(
        s.handle(grpc_request(
            "/grpc.health.v1.Health/Check",
            Full::new(Bytes::new()),
        ))
        .await,
    )
    .await;
    assert_eq!(code, tonic::Code::Unimplemented as i32);
    assert_eq!(
        message,
        "no decision service at /grpc.health.v1.Health/Check"
    );
}

#[tokio::test]
async fn the_health_check_fails_once_shutdown_begins() {
    let s = Arc::new(server(ServiceOptions::default()));
    assert!(!s.draining());
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let report = s
        .clone()
        .serve(socket, None, server_limits(), async {})
        .await;
    assert_eq!(report.accepted, 0);
    assert!(s.draining());
    let r = s.handle(get(HEALTH_PATH)).await;
    assert_eq!(r.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(text_of(r).await, "draining\n");
}

/// A request body that never ends.
struct Stalled;

impl hyper::body::Body for Stalled {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
        Poll::Pending
    }
}

/// A request body the client abandons.
struct Reset;

impl hyper::body::Body for Reset {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
        Poll::Ready(Some(Err(std::io::Error::other("stream reset"))))
    }
}

#[tokio::test(start_paused = true)]
async fn bodies_are_bounded_in_size_and_time() {
    let s = server(ServiceOptions {
        max_request_bytes: 64,
        body_timeout: Duration::from_secs(2),
        ..ServiceOptions::default()
    });
    let (code, message, _) = grpc_parts(
        s.handle(grpc_request(
            SHOULD_RATE_LIMIT,
            Full::new(Bytes::from(vec![0; 65])),
        ))
        .await,
    )
    .await;
    assert_eq!(code, tonic::Code::ResourceExhausted as i32);
    assert_eq!(message, "request body too large");

    let (code, _, _) = grpc_parts(s.handle(grpc_request(SHOULD_RATE_LIMIT, Stalled)).await).await;
    assert_eq!(code, tonic::Code::DeadlineExceeded as i32);

    let (code, _, _) = grpc_parts(s.handle(grpc_request(SHOULD_RATE_LIMIT, Reset)).await).await;
    assert_eq!(code, tonic::Code::Cancelled as i32);

    assert_eq!(requests(&s, "rls", "invalid"), 2.0);
    assert_eq!(requests(&s, "rls", "refused"), 1.0);
    // Refused before admission: never timed.
    assert_eq!(
        series(&s)["edgefront_decision_duration_seconds_count{frontend=\"rls\"}"],
        0.0
    );
}

/// A plain HTTP front end that holds each request until released.
struct Held {
    release: Arc<Notify>,
    started: Arc<Notify>,
}

impl Frontend for Held {
    fn name(&self) -> &'static str {
        "held"
    }

    fn path_prefix(&self) -> &str {
        "/v1/"
    }

    fn protocol(&self) -> Protocol {
        Protocol::Http
    }

    fn call(&self, req: Request<Bytes>) -> BoxFuture<'_, Answer> {
        Box::pin(async move {
            self.started.notify_one();
            self.release.notified().await;
            Answer {
                response: Response::new(full(req.into_body())),
                outcome: Outcome::Ok,
            }
        })
    }
}

fn held(admission: Admission) -> (Arc<DecisionServer>, Arc<Notify>, Arc<Notify>) {
    let release = Arc::new(Notify::new());
    let started = Arc::new(Notify::new());
    let s = DecisionServer::new(ServiceOptions {
        admission,
        ..ServiceOptions::default()
    })
    .with_frontend(Held {
        release: release.clone(),
        started: started.clone(),
    })
    .with_frontend(rls());
    (Arc::new(s), release, started)
}

fn post(body: &'static str) -> Request<Full<Bytes>> {
    Request::post("/v1/decide")
        .body(Full::new(Bytes::from(body)))
        .unwrap()
}

#[tokio::test(start_paused = true)]
async fn admission_bounds_decisions_running_and_waiting() {
    let (s, release, started) = held(Admission {
        max_in_flight: 1,
        max_queued: 1,
        queue_timeout: Duration::from_secs(1),
    });
    // The first takes the one slot.
    let first = tokio::spawn({
        let s = s.clone();
        async move { s.handle(post("first")).await }
    });
    started.notified().await;
    assert_eq!(s.in_flight(), 1);
    // The second waits.
    let second = tokio::spawn({
        let s = s.clone();
        async move { s.handle(post("second")).await }
    });
    while s.queued() == 0 {
        tokio::task::yield_now().await;
    }
    assert_eq!(series(&s)["edgefront_decision_queued"], 1.0);
    assert_eq!(series(&s)["edgefront_decision_in_flight"], 1.0);
    // The third finds the queue full and is refused at once, as a plain
    // HTTP refusal with Retry-After.
    let r = s.handle(post("third")).await;
    assert_eq!(r.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.headers()["retry-after"], "1");
    assert_eq!(text_of(r).await, "decision service overloaded\n");
    // So is a gRPC call whose deadline leaves no time to wait, with
    // UNAVAILABLE, whatever front end it is for.
    let mut call = grpc_request(
        SHOULD_RATE_LIMIT,
        Full::new(framed(&login("edge").encode_to_vec())),
    );
    call.headers_mut()
        .insert("grpc-timeout", "0m".parse().unwrap());
    let (code, message, _) = grpc_parts(s.handle(call).await).await;
    assert_eq!(code, tonic::Code::Unavailable as i32);
    assert_eq!(message, "decision service overloaded");

    // Releasing the first lets the second in.
    release.notify_one();
    assert_eq!(text_of(first.await.unwrap()).await, "first");
    started.notified().await;
    assert_eq!(s.queued(), 0);
    release.notify_one();
    assert_eq!(text_of(second.await.unwrap()).await, "second");
    assert_eq!(s.in_flight(), 0);

    assert_eq!(requests(&s, "held", "ok"), 2.0);
    assert_eq!(requests(&s, "held", "refused"), 1.0);
    assert_eq!(requests(&s, "rls", "refused"), 1.0);
}

#[tokio::test(start_paused = true)]
async fn a_waiting_request_is_refused_when_its_wait_runs_out() {
    let (s, release, started) = held(Admission {
        max_in_flight: 1,
        max_queued: 8,
        queue_timeout: Duration::from_millis(100),
    });
    let first = tokio::spawn({
        let s = s.clone();
        async move { s.handle(post("first")).await }
    });
    started.notified().await;
    let before = tokio::time::Instant::now();
    let r = s.handle(post("second")).await;
    assert_eq!(r.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(before.elapsed(), Duration::from_millis(100));
    // A gRPC deadline sooner than the queue timeout wins.
    let mut call = grpc_request(
        SHOULD_RATE_LIMIT,
        Full::new(framed(&login("edge").encode_to_vec())),
    );
    call.headers_mut()
        .insert("grpc-timeout", "20m".parse().unwrap());
    let before = tokio::time::Instant::now();
    let (code, _, _) = grpc_parts(s.handle(call).await).await;
    assert_eq!(code, tonic::Code::Unavailable as i32);
    assert_eq!(before.elapsed(), Duration::from_millis(20));
    assert_eq!(s.queued(), 0);
    release.notify_one();
    assert_eq!(first.await.unwrap().status(), StatusCode::OK);
}

#[tokio::test]
async fn no_queue_refuses_at_once() {
    let (s, release, started) = held(Admission {
        max_in_flight: 1,
        max_queued: 0,
        queue_timeout: Duration::from_secs(60),
    });
    let first = tokio::spawn({
        let s = s.clone();
        async move { s.handle(post("first")).await }
    });
    started.notified().await;
    assert_eq!(
        s.handle(post("second")).await.status(),
        StatusCode::SERVICE_UNAVAILABLE
    );
    release.notify_one();
    assert_eq!(first.await.unwrap().status(), StatusCode::OK);
}

fn tls_info(client: Option<ClientIdentity>) -> Arc<TlsInfo> {
    Arc::new(TlsInfo {
        server_name: None,
        alpn: Some(b"h2".to_vec()),
        client,
        version: 0x0304,
        cipher_suite: 0x1301,
    })
}

#[tokio::test]
async fn a_required_client_name_is_checked_on_tls_requests() {
    let s = server(ServiceOptions {
        client_san: Some("envoy.mesh.internal".into()),
        ..ServiceOptions::default()
    });
    let call = |info: Option<Arc<TlsInfo>>| {
        let mut r = grpc_request(
            SHOULD_RATE_LIMIT,
            Full::new(framed(&login("edge").encode_to_vec())),
        );
        if let Some(i) = info {
            r.extensions_mut().insert(i);
        }
        r
    };
    let identity = |dns: &[&str], uris: &[&str]| ClientIdentity {
        dns_names: dns.iter().map(|s| (*s).to_owned()).collect(),
        uris: uris.iter().map(|s| (*s).to_owned()).collect(),
        spiffe_id: None,
    };
    // Plain connections are not checked; a matching DNS or URI name passes.
    for info in [
        None,
        Some(tls_info(Some(identity(
            &["a.test", "envoy.mesh.internal"],
            &[],
        )))),
        Some(tls_info(Some(identity(&[], &["envoy.mesh.internal"])))),
    ] {
        let (code, _, _) = grpc_parts(s.handle(call(info)).await).await;
        assert_eq!(code, 0);
    }
    for info in [
        tls_info(None),
        tls_info(Some(identity(&["other.mesh.internal"], &["spiffe://x/y"]))),
    ] {
        let (code, message, _) = grpc_parts(s.handle(call(Some(info))).await).await;
        assert_eq!(code, tonic::Code::PermissionDenied as i32);
        assert_eq!(
            message,
            "client certificate does not carry the required name"
        );
    }
    assert_eq!(requests(&s, "rls", "denied"), 2.0);
    // An HTTP front end answers 403.
    let mut r = post("x");
    r.extensions_mut().insert(tls_info(None));
    let s2 = DecisionServer::new(ServiceOptions {
        client_san: Some("envoy.mesh.internal".into()),
        ..ServiceOptions::default()
    })
    .with_frontend(At("/v1/"));
    assert_eq!(s2.handle(r).await.status(), StatusCode::FORBIDDEN);
}

#[test]
fn grpc_timeouts_parse_as_the_spec_writes_them() {
    assert_eq!(grpc_timeout("1H"), Some(Duration::from_secs(3600)));
    assert_eq!(grpc_timeout("2M"), Some(Duration::from_secs(120)));
    assert_eq!(grpc_timeout("3S"), Some(Duration::from_secs(3)));
    assert_eq!(grpc_timeout("250m"), Some(Duration::from_millis(250)));
    assert_eq!(
        grpc_timeout("99999999u"),
        Some(Duration::from_micros(99_999_999))
    );
    assert_eq!(grpc_timeout("5n"), Some(Duration::from_nanos(5)));
    for bad in ["", "m", "123456789m", "1x", "-1S", "1.5S", "S1", "1 S"] {
        assert_eq!(grpc_timeout(bad), None, "{bad:?}");
    }
}

#[test]
fn outcomes_round_trip_through_their_numbers() {
    for o in Outcome::ALL {
        assert_eq!(Outcome::from_u8(o as u8), o);
    }
    assert_eq!(Outcome::from_u8(200), Outcome::Error);
    let names: Vec<&str> = Outcome::ALL.iter().map(|o| o.as_str()).collect();
    assert_eq!(
        names,
        ["ok", "over_limit", "invalid", "error", "refused", "denied"]
    );
}

#[test]
#[should_panic(expected = "overlaps")]
fn front_ends_may_not_share_a_prefix() {
    let _ = DecisionServer::new(ServiceOptions::default())
        .with_frontend(rls())
        .with_frontend(rls());
}

struct At(&'static str);

impl Frontend for At {
    fn name(&self) -> &'static str {
        "at"
    }
    fn path_prefix(&self) -> &str {
        self.0
    }
    fn protocol(&self) -> Protocol {
        Protocol::Http
    }
    fn call(&self, _: Request<Bytes>) -> BoxFuture<'_, Answer> {
        Box::pin(async {
            Answer {
                response: Response::new(full("")),
                outcome: Outcome::Error,
            }
        })
    }
}

#[test]
fn prefixes_must_be_paths_clear_of_the_servers_own() {
    for prefix in ["v1/", "/", "/metrics", "/health"] {
        let r = std::panic::catch_unwind(|| {
            let _ = DecisionServer::new(ServiceOptions::default()).with_frontend(At(prefix));
        });
        assert!(r.is_err(), "{prefix:?} accepted");
    }
}

#[tokio::test]
async fn front_end_errors_are_counted_as_errors() {
    let s = DecisionServer::new(ServiceOptions::default()).with_frontend(At("/v1/"));
    assert_eq!(s.handle(post("x")).await.status(), StatusCode::OK);
    assert_eq!(requests(&s, "at", "error"), 1.0);
    let dbg = format!("{s:?}");
    assert!(dbg.contains("[\"at\"]"), "{dbg}");
}

fn fixture(name: &str) -> String {
    format!(
        "{}/../edgefront-core/tests/fixtures/tls/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn tls_files_become_the_proxys_tls_block() {
    let files = TlsFiles {
        cert_file: fixture("default.crt"),
        key_file: fixture("default.key"),
        client_ca_file: Some(fixture("ca.crt")),
    };
    let tls = tls_config(&files);
    assert_eq!(tls.certificates.len(), 1);
    assert_eq!(tls.min_version, TlsVersion::Tls12);
    assert_eq!(
        tls.cipher_suites
            .as_ref()
            .unwrap()
            .iter()
            .map(|s| s.id)
            .collect::<Vec<_>>(),
        [0xc02b, 0xc02f, 0xc02c, 0xc030, 0xcca9, 0xcca8]
    );
    assert!(!tls.ocsp.stapling);
    let auth = tls.client_auth.as_ref().unwrap();
    assert!(auth.required);
    assert_eq!(auth.ca_file, fixture("ca.crt"));
    let acceptor = tls_acceptor(&files).unwrap();
    assert_eq!(acceptor.current().certificates().len(), 1);
    assert_eq!(acceptor.in_progress(), 0);

    let missing = TlsFiles {
        cert_file: fixture("absent.crt"),
        ..files
    };
    let e = tls_acceptor(&missing).unwrap_err();
    assert!(e.contains("absent.crt"), "{e}");
    assert_eq!(
        tls_config(&missing).certificates[0].key_file,
        fixture("default.key")
    );
}

#[test]
fn defaults() {
    let o = ServiceOptions::default();
    assert_eq!(o.max_request_bytes, 1 << 20);
    assert_eq!(o.body_timeout, Duration::from_secs(10));
    assert_eq!(o.admission.max_in_flight, 1024);
    assert_eq!(o.admission.max_queued, 4096);
    assert_eq!(o.admission.queue_timeout, Duration::from_millis(100));
    assert!(server_limits().http2.unwrap().cleartext);
}

/// A response's status, headers, data and trailers, read whole.
async fn wire(r: Response<Body>) -> (StatusCode, http::HeaderMap, Bytes, Option<http::HeaderMap>) {
    let (parts, body) = r.into_parts();
    let collected = body.collect().await.unwrap();
    let trailers = collected.trailers().cloned();
    (parts.status, parts.headers, collected.to_bytes(), trailers)
}

const SPENT: &str = "
domain: edge
descriptors:
  - key: path
    value: /login
    rate_limit: {unit: hour, requests_per_unit: 1}
  - key: path
    value: /quota
    rate_limit: {unit: minute, requests_per_unit: 5, quota_mode: true}
    metadata: {tier: gold}
";

fn spent(headers: bool, metadata: bool) -> RateLimitService {
    let cfg = DescriptorConfig::load(&[("edge.yaml", SPENT)], false).unwrap();
    let mut s = RateLimitService::new(Arc::new(DescriptorLimiter::new(cfg, 1 << 10)))
        .with_clock(|| 1_700_000_000)
        .with_response_dynamic_metadata(metadata);
    if headers {
        s = s.with_response_headers(rls::ResponseHeaders::default());
    }
    s
}

fn descriptor(path: &str) -> RateLimitDescriptor {
    RateLimitDescriptor {
        entries: vec![rate_limit_descriptor::Entry {
            key: "path".into(),
            value: path.into(),
        }],
        ..RateLimitDescriptor::default()
    }
}

#[tokio::test]
async fn whole_calls_are_answered_byte_for_byte_as_tonic_answers_them() {
    use super::proto::envoy::extensions::common::ratelimit::v3::rate_limit_descriptor::RateLimitOverride;
    let mut over_unitless = login("edge");
    over_unitless.descriptors[0].limit = Some(RateLimitOverride {
        requests_per_unit: 3,
        unit: 0,
        unit_multiplier: None,
    });
    let mut mixed = login("edge");
    mixed.descriptors.push(descriptor("/quota"));
    mixed.descriptors.push(descriptor("/other"));
    mixed.hits_addend = 2;
    let calls = [
        login("edge"),
        // Over the limit by now.
        login("edge"),
        mixed.clone(),
        mixed,
        login(""),
        RateLimitRequest {
            domain: "edge".into(),
            ..RateLimitRequest::default()
        },
        over_unitless,
    ];
    for (headers, metadata) in [(false, false), (true, false), (true, true)] {
        // The same service twice: one answers directly, one through tonic.
        let (direct, tonic) = (spent(headers, metadata), spent(headers, metadata));
        for (i, call) in calls.iter().enumerate() {
            let req = grpc_request(SHOULD_RATE_LIMIT, framed(&call.encode_to_vec()));
            let now = direct.answer_whole(&req).expect("answered directly");
            let then = tonic
                .answer(req.map(|b| tonic::body::Body::new(Full::new(b))))
                .await;
            assert_eq!(now.outcome, then.outcome, "call {i}");
            let (mut now, mut then) = (wire(now.response).await, wire(then.response).await);
            if metadata && now.2.len() > 5 {
                // The metadata's maps are hash maps, each written in its
                // own order: the messages are equal, the bytes may not be.
                assert_eq!(now.2[..5], then.2[..5], "call {i}: the prefix");
                assert_eq!(
                    RateLimitResponse::decode(&now.2[5..]).unwrap(),
                    RateLimitResponse::decode(&then.2[5..]).unwrap(),
                    "call {i}"
                );
                (now.2, then.2) = (Bytes::new(), Bytes::new());
            }
            assert_eq!(
                now, then,
                "call {i} with headers {headers}, metadata {metadata}"
            );
        }
    }
    // Every kind of answer was among them.
    let s = spent(true, true);
    let outcomes: Vec<Outcome> = calls
        .iter()
        .map(|c| {
            let req = grpc_request(SHOULD_RATE_LIMIT, framed(&c.encode_to_vec()));
            s.answer_whole(&req).unwrap().outcome
        })
        .collect();
    for o in [Outcome::Ok, Outcome::OverLimit, Outcome::Invalid] {
        assert!(outcomes.contains(&o), "{o:?} in {outcomes:?}");
    }
}

#[tokio::test]
async fn anything_but_one_plain_message_is_left_to_tonic() {
    let s = rls();
    let message = login("edge").encode_to_vec();
    let one = framed(&message);
    let mut two = one.to_vec();
    two.extend_from_slice(&one);
    let mut compressed = one.to_vec();
    compressed[0] = 1;
    let mut short = one.to_vec();
    short.pop();
    let mut huge = vec![0];
    huge.extend_from_slice(&(4u32 << 20 | 1).to_be_bytes());
    huge.resize(5 + (4 << 20) + 1, 0);
    let cases: [(&str, Bytes, Option<&str>); 7] = [
        (
            "/envoy.service.ratelimit.v3.RateLimitService/Other",
            one.clone(),
            None,
        ),
        (SHOULD_RATE_LIMIT, one.clone(), Some("gzip")),
        (SHOULD_RATE_LIMIT, compressed.into(), None),
        (SHOULD_RATE_LIMIT, short.into(), None),
        (SHOULD_RATE_LIMIT, Bytes::new(), None),
        (SHOULD_RATE_LIMIT, framed(&[0xff; 7]), None),
        (SHOULD_RATE_LIMIT, huge.into(), None),
    ];
    for (i, (path, body, encoding)) in cases.into_iter().enumerate() {
        let mut req = grpc_request(path, body);
        if let Some(e) = encoding {
            req.headers_mut()
                .insert("grpc-encoding", http::HeaderValue::from_static(e));
        }
        assert!(s.answer_whole(&req).is_none(), "case {i}");
        // Served, through tonic, as before.
        let answer = Frontend::call(&s, req).await;
        let (code, _, _) = grpc_parts(answer.response).await;
        assert_ne!(code, 0, "case {i}");
        assert_eq!(answer.outcome, Outcome::Invalid, "case {i}");
    }
    // No counter moved: the one login allowed is still there.
    let req = grpc_request(SHOULD_RATE_LIMIT, one);
    assert_eq!(s.answer_whole(&req).unwrap().outcome, Outcome::Ok);
    // Two messages on a unary call: tonic decides the first, so the call
    // is left to tonic too.
    let req = grpc_request(SHOULD_RATE_LIMIT, Bytes::from(two));
    assert!(s.answer_whole(&req).is_none());
    let answer = Frontend::call(&s, req).await;
    assert_eq!(answer.outcome, Outcome::OverLimit);
    let (code, _, body) = grpc_parts(answer.response).await;
    assert_eq!(code, 0);
    let r = RateLimitResponse::decode(&body[5..]).unwrap();
    assert_eq!(r.overall_code, i32::from(Code::OverLimit));
}

#[tokio::test]
async fn bodies_written_without_boxing_end_as_they_should() {
    let empty = full(Bytes::new());
    assert!(empty.is_end_stream());
    assert_eq!(empty.size_hint().exact(), Some(0));
    assert!(Body::default().is_end_stream());
    assert_eq!(Body::default().size_hint().exact(), Some(0));

    let text = full("hello");
    assert!(!text.is_end_stream());
    assert_eq!(text.size_hint().exact(), Some(5));
    let collected = text.collect().await.unwrap();
    assert!(collected.trailers().is_none());
    assert_eq!(collected.to_bytes(), "hello");

    let mut ok = Body::grpc_ok(framed(b"\x08\x01"));
    assert!(!ok.is_end_stream());
    assert_eq!(ok.size_hint().exact(), None);
    let mut frames = Vec::new();
    while let Some(f) = ok.frame().await {
        frames.push(f.unwrap());
    }
    assert!(ok.is_end_stream());
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0].data_ref().unwrap(), &framed(b"\x08\x01"));
    assert_eq!(frames[1].trailers_ref().unwrap()["grpc-status"], "0");
    assert!(ok.frame().await.is_none());

    let wrapped = Body::from(tonic::body::Body::new(Full::new(Bytes::from_static(
        b"abc",
    ))));
    assert_eq!(wrapped.size_hint().exact(), Some(3));
    assert_eq!(wrapped.collect().await.unwrap().to_bytes(), "abc");
}

/// A body whose bytes arrive when `arrive` is notified.
struct Later {
    arrive: Arc<Notify>,
    bytes: Option<Bytes>,
    waiting: Option<Pin<Box<tokio::sync::futures::OwnedNotified>>>,
}

impl Later {
    fn new(arrive: &Arc<Notify>, bytes: Bytes) -> Later {
        Later {
            arrive: arrive.clone(),
            bytes: Some(bytes),
            waiting: None,
        }
    }
}

impl hyper::body::Body for Later {
    type Data = Bytes;
    type Error = std::io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, std::io::Error>>> {
        if self.bytes.is_none() {
            return Poll::Ready(None);
        }
        let arrive = self.arrive.clone();
        let waiting = self
            .waiting
            .get_or_insert_with(|| Box::pin(arrive.notified_owned()));
        match waiting.as_mut().poll(cx) {
            Poll::Ready(()) => Poll::Ready(self.bytes.take().map(|b| Ok(Frame::data(b)))),
            Poll::Pending => Poll::Pending,
        }
    }
}

#[test]
fn the_body_clock_ticks_a_tenth_of_the_timeout() {
    for (timeout, tick, ticks) in [
        (Duration::from_secs(10), Duration::from_secs(1), 11),
        (Duration::from_secs(60), Duration::from_secs(1), 61),
        (Duration::from_secs(2), Duration::from_millis(200), 11),
        (Duration::from_millis(5), Duration::from_millis(1), 6),
        (Duration::ZERO, Duration::from_millis(1), 1),
    ] {
        let clock = BodyClock::new(timeout);
        assert_eq!(clock.tick, tick, "{timeout:?}");
        assert_eq!(clock.ticks(timeout), ticks, "{timeout:?}");
        // At least the timeout: the tick it starts in may be all but gone.
        assert!(tick * u32::try_from(ticks - 1).unwrap() >= timeout);
    }
}

#[tokio::test(start_paused = true)]
async fn bodies_on_their_way_share_one_clock() {
    let timeout = Duration::from_secs(2);
    let s = Arc::new(server(ServiceOptions {
        body_timeout: timeout,
        ..ServiceOptions::default()
    }));
    let message = framed(&login("edge").encode_to_vec());
    // A whole body never starts the clock.
    let (code, _, _) = grpc_parts(
        s.handle(grpc_request(SHOULD_RATE_LIMIT, Full::new(message.clone())))
            .await,
    )
    .await;
    assert_eq!(code, 0);
    assert!(!s.bodies.ticking());

    // Bodies that arrive, at once and after a while, are decided.
    let arrive = Arc::new(Notify::new());
    let calls: Vec<_> = (0..3)
        .map(|_| {
            let (s, body) = (s.clone(), Later::new(&arrive, message.clone()));
            tokio::spawn(async move { s.handle(grpc_request(SHOULD_RATE_LIMIT, body)).await })
        })
        .collect();
    tokio::task::yield_now().await;
    assert!(s.bodies.ticking());
    assert_eq!(s.bodies.waiting.load(Ordering::SeqCst), 3);
    tokio::time::sleep(Duration::from_millis(1500)).await;
    arrive.notify_waiters();
    for c in calls {
        let (code, _, body) = grpc_parts(c.await.unwrap()).await;
        assert_eq!(code, 0);
        let r = RateLimitResponse::decode(&body[5..]).unwrap();
        assert_eq!(r.overall_code, i32::from(Code::OverLimit));
    }
    assert_eq!(s.bodies.waiting.load(Ordering::SeqCst), 0);
    // The next tick finds none waiting and stops.
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert!(!s.bodies.ticking());

    // One that never arrives is refused after the timeout and at most a
    // tick more, whenever in a tick it starts.
    for offset in [Duration::ZERO, Duration::from_millis(150)] {
        tokio::time::sleep(offset).await;
        let started = tokio::time::Instant::now();
        let (code, _, _) =
            grpc_parts(s.handle(grpc_request(SHOULD_RATE_LIMIT, Stalled)).await).await;
        assert_eq!(code, tonic::Code::DeadlineExceeded as i32);
        let waited = started.elapsed();
        assert!(waited >= timeout, "{waited:?}");
        assert!(waited <= timeout + s.bodies.tick * 2, "{waited:?}");
    }
    assert_eq!(requests(&s, "rls", "refused"), 2.0);

    // A body waiting across a stop starts the clock again: the ticker
    // that finds none waiting and the body that starts it race.
    for _ in 0..50 {
        let body = Later::new(&arrive, message.clone());
        let s2 = s.clone();
        let call =
            tokio::spawn(async move { s2.handle(grpc_request(SHOULD_RATE_LIMIT, body)).await });
        tokio::task::yield_now().await;
        assert!(s.bodies.ticking());
        arrive.notify_waiters();
        call.await.unwrap();
        tokio::time::sleep(s.bodies.tick / 3).await;
    }

    // With the server gone the ticker goes too, at its next tick.
    let stalled = {
        let s = s.clone();
        tokio::spawn(async move { s.handle(grpc_request(SHOULD_RATE_LIMIT, Stalled)).await })
    };
    tokio::task::yield_now().await;
    assert!(s.bodies.ticking());
    stalled.abort();
    drop(s);
    let tasks = || {
        tokio::runtime::Handle::current()
            .metrics()
            .num_alive_tasks()
    };
    tokio::task::yield_now().await;
    assert_eq!(tasks(), 1, "the ticker");
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(tasks(), 0);
}
