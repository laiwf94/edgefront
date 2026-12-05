//! A route's policy on the proxy's request path, over real TCP: a route
//! timeout shorter or longer than its cluster's, retries a route turns on,
//! off or bounds with its own per-try timeout, request and response header
//! edits, the three host rewrites, and a reload that changes them.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use edgefront_core::clock::MonotonicClock;
use edgefront_core::config::Config;
use edgefront_core::listener::{Handler, ServerLimits, serve};
use edgefront_proxy::balancer::rng::SplitMix64;
use edgefront_proxy::server::Proxy;
use http::{HeaderMap, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use tokio::net::TcpListener;
use tokio::sync::oneshot;

struct Running {
    addr: SocketAddr,
    proxy: Arc<Proxy>,
    _stop: oneshot::Sender<()>,
}

async fn start(config: &str) -> Running {
    let cfg = Config::from_json(config.as_bytes()).expect("a valid config");
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel::<()>();
    let proxy = Arc::new(Proxy::with_sources(
        &cfg,
        MonotonicClock::shared(),
        Arc::new(SplitMix64::new(42)),
    ));
    tokio::spawn(serve(
        listener,
        Arc::clone(&proxy),
        ServerLimits::default(),
        async move {
            let _ = stopped.await;
        },
    ));
    Running {
        addr,
        proxy,
        _stop: stop,
    }
}

/// An endpoint that answers `status` after `delay`, records the headers
/// of every request it gets, and sends `x-upstream: <name>` and
/// `x-internal: secret` back.
struct Echo {
    name: &'static str,
    status: StatusCode,
    delay: Duration,
    seen: Mutex<Vec<HeaderMap>>,
}

impl Echo {
    fn new(name: &'static str, status: StatusCode, delay: Duration) -> Arc<Echo> {
        Arc::new(Echo {
            name,
            status,
            delay,
            seen: Mutex::new(Vec::new()),
        })
    }

    fn ok(name: &'static str) -> Arc<Echo> {
        Echo::new(name, StatusCode::OK, Duration::ZERO)
    }

    fn seen(&self) -> Vec<HeaderMap> {
        self.seen.lock().unwrap().clone()
    }

    fn last(&self) -> HeaderMap {
        self.seen().pop().expect("a request reached the endpoint")
    }

    fn count(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

impl Handler for Echo {
    type Body = Full<Bytes>;

    async fn call(self: Arc<Self>, req: Request<Incoming>, _: SocketAddr) -> Response<Full<Bytes>> {
        self.seen.lock().unwrap().push(req.headers().clone());
        let _ = req.into_body().collect().await;
        tokio::time::sleep(self.delay).await;
        let mut resp = Response::new(Full::new(Bytes::from_static(b"hello")));
        *resp.status_mut() = self.status;
        let h = resp.headers_mut();
        h.insert("x-upstream", self.name.parse().unwrap());
        h.insert("x-internal", "secret".parse().unwrap());
        resp
    }
}

async fn listen(h: Arc<Echo>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let limits = ServerLimits {
        drain_timeout: Duration::from_millis(100),
        ..ServerLimits::default()
    };
    tokio::spawn(serve(listener, h, limits, std::future::pending::<()>()));
    addr
}

type Http = Client<HttpConnector, Full<Bytes>>;

fn client() -> Http {
    Client::builder(TokioExecutor::new()).build_http()
}

/// What the client got back.
struct Got {
    status: StatusCode,
    headers: HeaderMap,
    took: Duration,
}

impl Got {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}

async fn send(c: &Http, addr: SocketAddr, target: &str, headers: &[(&str, &str)]) -> Got {
    let mut req = Request::builder()
        .uri(format!("http://{addr}{target}"))
        .header("host", "app.example.com");
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let began = Instant::now();
    let resp = c.request(req.body(Full::default()).unwrap()).await.unwrap();
    let (head, body) = resp.into_parts();
    body.collect().await.unwrap();
    Got {
        status: head.status,
        headers: head.headers,
        took: began.elapsed(),
    }
}

fn values<'a>(h: &'a HeaderMap, name: &str) -> Vec<&'a str> {
    h.get_all(name)
        .iter()
        .map(|v| v.to_str().unwrap())
        .collect()
}

const MS: Duration = Duration::from_millis(1);

#[tokio::test]
async fn a_route_timeout_overrides_the_cluster_timeout() {
    let slow = listen(Echo::new("slow", StatusCode::OK, 400 * MS)).await;
    let cfg = format!(
        r#"{{"listen":"127.0.0.1:0","clusters":[
            {{"name":"patient","endpoints":[{{"address":"{slow}"}}],"timeout":"5s"}},
            {{"name":"tight","endpoints":[{{"address":"{slow}"}}],"timeout":"100ms"}}],
          "routes":[
            {{"path_prefix":"/patient/short","cluster":"patient","timeout":"100ms",
              "response_headers":{{"add":[{{"name":"x-route","value":"short"}}]}}}},
            {{"path_prefix":"/patient","cluster":"patient"}},
            {{"path_prefix":"/tight/long","cluster":"tight","timeout":"5s"}},
            {{"path_prefix":"/tight/none","cluster":"tight","timeout":"0s"}},
            {{"path_prefix":"/tight","cluster":"tight"}}]}}"#
    );
    let p = start(&cfg).await;
    let c = client();

    // The route's 100 ms cuts what the cluster's 5 s would have waited
    // for, and its response edits reach the proxy's own 504.
    let got = send(&c, p.addr, "/patient/short", &[]).await;
    assert_eq!(got.status, StatusCode::GATEWAY_TIMEOUT);
    assert!(got.took < 400 * MS, "took {:?}", got.took);
    assert_eq!(got.header("x-route"), Some("short"));
    let got = send(&c, p.addr, "/patient", &[]).await;
    assert_eq!(got.status, StatusCode::OK);
    assert!(got.took >= 400 * MS);

    // A longer route timeout, or none, outlasts the cluster's 100 ms.
    let got = send(&c, p.addr, "/tight", &[]).await;
    assert_eq!(got.status, StatusCode::GATEWAY_TIMEOUT);
    for path in ["/tight/long", "/tight/none"] {
        let got = send(&c, p.addr, path, &[]).await;
        assert_eq!(got.status, StatusCode::OK, "{path}");
        assert_eq!(got.header("x-upstream"), Some("slow"));
    }
}

#[tokio::test]
async fn route_retries_override_the_cluster() {
    let bad = Echo::new("bad", StatusCode::SERVICE_UNAVAILABLE, Duration::ZERO);
    let good = Echo::ok("good");
    let (bad_addr, good_addr) = (
        listen(Arc::clone(&bad)).await,
        listen(Arc::clone(&good)).await,
    );
    let stalled = Echo::new("stalled", StatusCode::OK, 2_000 * MS);
    let stalled_addr = listen(Arc::clone(&stalled)).await;
    let cfg = format!(
        r#"{{"listen":"127.0.0.1:0","clusters":[
            {{"name":"plain","endpoints":[{{"address":"{bad_addr}"}},{{"address":"{good_addr}"}}]}},
            {{"name":"retrying","endpoints":[{{"address":"{bad_addr}"}},{{"address":"{good_addr}"}}],
              "retry":{{"max_retries":2,"retry_on":[503]}}}},
            {{"name":"mixed","endpoints":[{{"address":"{stalled_addr}"}},{{"address":"{good_addr}"}}]}}],
          "routes":[
            {{"path_prefix":"/on","cluster":"plain","retry":{{"max_retries":1,"retry_on":[503]}}}},
            {{"path_prefix":"/plain","cluster":"plain"}},
            {{"path_prefix":"/off","cluster":"retrying","retry":{{"max_retries":0}}}},
            {{"path_prefix":"/retrying","cluster":"retrying"}},
            {{"path_prefix":"/per-try","cluster":"mixed",
              "retry":{{"max_retries":1,"per_try_timeout":"150ms"}}}}]}}"#
    );
    let p = start(&cfg).await;
    let c = client();
    // Only a route that retries gives a cluster without retries a budget.
    assert!(p.proxy.retry_budget_balance("plain").is_some());
    assert!(p.proxy.retry_budget_balance("retrying").is_some());
    assert!(p.proxy.retry_budget_balance("mixed").is_some());

    // Round robin alternates the two endpoints: without retries half the
    // requests get the 503; a route that retries gets every one through.
    let tally = |statuses: Vec<StatusCode>| {
        let ok = statuses.iter().filter(|s| **s == StatusCode::OK).count();
        (ok, statuses.len() - ok)
    };
    for (path, want) in [
        ("/on", (10, 0)),
        ("/plain", (5, 5)),
        ("/off", (5, 5)),
        ("/retrying", (10, 0)),
    ] {
        let mut statuses = Vec::new();
        for _ in 0..10 {
            statuses.push(send(&c, p.addr, path, &[]).await.status);
        }
        assert_eq!(tally(statuses), want, "{path}");
    }

    // The route's per-try timeout gives up on the stalled endpoint and
    // retries the other well before its 2 s answer.
    for _ in 0..4 {
        let got = send(&c, p.addr, "/per-try", &[]).await;
        assert_eq!(got.status, StatusCode::OK);
        assert_eq!(got.header("x-upstream"), Some("good"));
        assert!(got.took < 1_500 * MS, "took {:?}", got.took);
    }
    assert!(stalled.count() >= 1);
}

#[tokio::test]
async fn header_edits_and_host_rewrites_reach_the_upstream() {
    let a = Echo::ok("a");
    let a_addr = listen(Arc::clone(&a)).await;
    let cfg = format!(
        r#"{{"listen":"127.0.0.1:0","clusters":[{{"name":"c","endpoints":[{{"address":"{a_addr}"}}]}}],
          "routes":[
            {{"path_prefix":"/edit","cluster":"c",
              "request_headers":{{"remove":["x-secret"],"add":[
                {{"name":"x-route","value":"edit"}},
                {{"name":"x-tag","value":"b","action":"append"}},
                {{"name":"x-env","value":"prod","action":"overwrite"}},
                {{"name":"x-keep","value":"no","action":"add_if_absent"}},
                {{"name":"x-fresh","value":"yes","action":"add_if_absent"}},
                {{"name":"x-missing","value":"z","action":"overwrite_if_present"}}]}},
              "response_headers":{{"remove":["x-internal"],"add":[
                {{"name":"x-served-by","value":"edge"}},
                {{"name":"x-upstream","value":"hidden","action":"overwrite"}}]}},
              "host_rewrite":{{"literal":"backend.internal:8080"}}}},
            {{"path_prefix":"/by-header","cluster":"c",
              "host_rewrite":{{"header":"x-upstream-host"}},
              "request_headers":{{"remove":["x-upstream-host"]}}}},
            {{"path_prefix":"/endpoint","cluster":"c","host_rewrite":{{"endpoint":true}}}},
            {{"path_prefix":"/","cluster":"c"}}]}}"#
    );
    let p = start(&cfg).await;
    let c = client();

    let sent = [
        ("x-secret", "s"),
        ("x-tag", "a"),
        ("x-env", "dev"),
        ("x-keep", "yes"),
    ];
    let got = send(&c, p.addr, "/edit", &sent).await;
    assert_eq!(got.status, StatusCode::OK);
    assert_eq!(got.header("x-internal"), None);
    assert_eq!(got.header("x-served-by"), Some("edge"));
    assert_eq!(values(&got.headers, "x-upstream"), ["hidden"]);
    let seen = a.last();
    assert!(!seen.contains_key("x-secret"));
    assert_eq!(values(&seen, "x-route"), ["edit"]);
    assert_eq!(values(&seen, "x-tag"), ["a", "b"]);
    assert_eq!(values(&seen, "x-env"), ["prod"]);
    assert_eq!(values(&seen, "x-keep"), ["yes"]);
    assert_eq!(values(&seen, "x-fresh"), ["yes"]);
    assert!(!seen.contains_key("x-missing"));
    assert_eq!(values(&seen, "host"), ["backend.internal:8080"]);
    // The client's host still travels in the forwarding headers.
    assert_eq!(values(&seen, "x-forwarded-host"), ["app.example.com"]);

    let got = send(
        &c,
        p.addr,
        "/by-header",
        &[("x-upstream-host", "blue.internal")],
    )
    .await;
    assert_eq!(got.status, StatusCode::OK);
    let seen = a.last();
    assert_eq!(values(&seen, "host"), ["blue.internal"]);
    assert!(!seen.contains_key("x-upstream-host"));
    // Without the header, or with one that is no authority, the host
    // stays the client's.
    for headers in [&[][..], &[("x-upstream-host", "a b")][..]] {
        send(&c, p.addr, "/by-header", headers).await;
        assert_eq!(values(&a.last(), "host"), ["app.example.com"]);
    }

    send(&c, p.addr, "/endpoint", &[]).await;
    assert_eq!(values(&a.last(), "host"), [a_addr.as_str()]);

    // A route without a policy changes nothing.
    let got = send(&c, p.addr, "/plain", &[("x-secret", "s")]).await;
    assert_eq!(got.header("x-internal"), Some("secret"));
    assert_eq!(got.header("x-upstream"), Some("a"));
    let seen = a.last();
    assert_eq!(values(&seen, "x-secret"), ["s"]);
    assert_eq!(values(&seen, "host"), ["app.example.com"]);
}

/// Each retry of a route that rewrites the host to the endpoint carries
/// the address of the endpoint it goes to.
#[tokio::test]
async fn the_endpoint_rewrite_follows_each_attempt() {
    let bad = Echo::new("bad", StatusCode::SERVICE_UNAVAILABLE, Duration::ZERO);
    let good = Echo::ok("good");
    let (bad_addr, good_addr) = (
        listen(Arc::clone(&bad)).await,
        listen(Arc::clone(&good)).await,
    );
    let cfg = format!(
        r#"{{"listen":"127.0.0.1:0","clusters":[
            {{"name":"c","endpoints":[{{"address":"{bad_addr}"}},{{"address":"{good_addr}"}}]}}],
          "routes":[{{"cluster":"c","host_rewrite":{{"endpoint":true}},
                     "retry":{{"max_retries":1,"retry_on":[503]}}}}]}}"#
    );
    let p = start(&cfg).await;
    let c = client();
    for _ in 0..4 {
        assert_eq!(send(&c, p.addr, "/", &[]).await.status, StatusCode::OK);
    }
    assert!(bad.count() >= 2);
    for seen in bad.seen() {
        assert_eq!(values(&seen, "host"), [bad_addr.as_str()]);
    }
    for seen in good.seen() {
        assert_eq!(values(&seen, "host"), [good_addr.as_str()]);
    }
}

#[tokio::test]
async fn a_reload_changes_the_route_policy() {
    let a = Echo::new("a", StatusCode::OK, 200 * MS);
    let a_addr = listen(Arc::clone(&a)).await;
    let cfg = |version: &str, timeout: &str| {
        format!(
            r#"{{"listen":"127.0.0.1:0","clusters":[{{"name":"c","endpoints":[{{"address":"{a_addr}"}}]}}],
              "routes":[{{"cluster":"c","timeout":"{timeout}",
                "request_headers":{{"add":[{{"name":"x-version","value":"{version}","action":"overwrite"}}]}}}}]}}"#
        )
    };
    let p = start(&cfg("1", "5s")).await;
    let c = client();
    let got = send(&c, p.addr, "/", &[("x-version", "client")]).await;
    assert_eq!(got.status, StatusCode::OK);
    assert_eq!(values(&a.last(), "x-version"), ["1"]);

    let next = Config::from_json(cfg("2", "50ms").as_bytes()).unwrap();
    p.proxy.reload(&next).unwrap();
    let got = send(&c, p.addr, "/", &[]).await;
    assert_eq!(got.status, StatusCode::GATEWAY_TIMEOUT);
    assert_eq!(values(&a.last(), "x-version"), ["2"]);
}
