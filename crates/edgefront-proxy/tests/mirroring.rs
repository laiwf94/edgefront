//! A route's `mirror` on the proxy's request path, over real TCP: copies
//! that reach every endpoint of the shadow cluster with the shadow host
//! and the whole body while the client gets the live cluster's answer, a
//! sampled share, a body over the cap, a shadow that never answers or
//! cannot be reached and never delays a primary, and counts that carry
//! over a reload keeping the mirror.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bytes::Bytes;
use edgefront_core::clock::MonotonicClock;
use edgefront_core::config::Config;
use edgefront_core::listener::{Handler, ServerLimits, serve};
use edgefront_proxy::balancer::rng::SplitMix64;
use edgefront_proxy::fakeupstream::Server as Fake;
use edgefront_proxy::server::Proxy;
use http::{Request, Response, StatusCode};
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

async fn listen<H: Handler>(h: Arc<H>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let limits = ServerLimits {
        drain_timeout: Duration::from_millis(100),
        ..ServerLimits::default()
    };
    tokio::spawn(serve(listener, h, limits, std::future::pending::<()>()));
    addr
}

/// What a shadow endpoint saw of one copy.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Copy {
    method: String,
    target: String,
    host: String,
    request_id: String,
    body: Bytes,
}

/// A shadow endpoint that records every copy and answers 500, which the
/// client must never see.
#[derive(Default)]
struct Shadow {
    seen: Mutex<Vec<Copy>>,
}

impl Shadow {
    fn seen(&self) -> Vec<Copy> {
        self.seen.lock().unwrap().clone()
    }
}

impl Handler for Shadow {
    type Body = Full<Bytes>;

    async fn call(self: Arc<Self>, req: Request<Incoming>, _: SocketAddr) -> Response<Full<Bytes>> {
        let header = |name: &str| {
            req.headers()
                .get(name)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_owned()
        };
        let (host, request_id) = (header("host"), header("x-request-id"));
        let method = req.method().to_string();
        let target = req.uri().to_string();
        let body = req.into_body().collect().await.unwrap().to_bytes();
        self.seen.lock().unwrap().push(Copy {
            method,
            target,
            host,
            request_id,
            body,
        });
        let mut resp = Response::new(Full::new(Bytes::from_static(b"from the shadow")));
        *resp.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
        resp
    }
}

/// An endpoint that accepts connections and never reads or answers.
async fn stalled() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        let mut held = Vec::new();
        while let Ok((conn, _)) = listener.accept().await {
            held.push(conn);
        }
    });
    addr
}

/// An address nothing listens on.
async fn dead() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    listener.local_addr().unwrap().to_string()
}

/// A config with a `live` cluster on `live`, a `shadow` cluster over
/// `shadows`, and one route to `live` mirrored to `shadow` with `mirror`'s
/// extra fields.
fn config(live: &str, shadows: &[&str], mirror: &str) -> String {
    let endpoints: Vec<String> = shadows
        .iter()
        .map(|a| format!(r#"{{"address":"{a}"}}"#))
        .collect();
    format!(
        r#"{{"listen":"127.0.0.1:0",
            "routes":[{{"path_prefix":"/","cluster":"live","mirror":{{"cluster":"shadow"{mirror}}}}}],
            "clusters":[{{"name":"live","endpoints":[{{"address":"{live}"}}]}},
                        {{"name":"shadow","endpoints":[{}]}}]}}"#,
        endpoints.join(",")
    )
}

type Http = Client<HttpConnector, Full<Bytes>>;

fn client() -> Http {
    Client::builder(TokioExecutor::new()).build_http()
}

/// Sends a request and returns its status, the upstream that answered and
/// the time to the end of the response body.
async fn send(c: &Http, addr: SocketAddr, method: &str, target: &str, body: Bytes) -> Answer {
    let began = Instant::now();
    let req = Request::builder()
        .method(method)
        .uri(format!("http://{addr}{target}"))
        .header("host", "app.example.com")
        .body(Full::new(body))
        .unwrap();
    let resp = c.request(req).await.unwrap();
    let status = resp.status();
    let upstream = resp
        .headers()
        .get("x-upstream")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    resp.into_body().collect().await.unwrap();
    Answer {
        status,
        upstream,
        took: began.elapsed(),
    }
}

struct Answer {
    status: StatusCode,
    upstream: String,
    took: Duration,
}

async fn eventually(what: &str, mut ok: impl FnMut() -> bool) {
    for _ in 0..1_000 {
        if ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test]
async fn copies_reach_the_shadow_cluster_and_never_the_client() {
    let live = listen(Arc::new(Fake::new("live"))).await;
    let (a, b) = (Arc::new(Shadow::default()), Arc::new(Shadow::default()));
    let (a_addr, b_addr) = (listen(Arc::clone(&a)).await, listen(Arc::clone(&b)).await);
    let p = start(&config(&live, &[&a_addr, &b_addr], "")).await;
    let c = client();

    for n in 0..20 {
        let body = Bytes::from(format!("order {n}"));
        let got = send(&c, p.addr, "POST", &format!("/orders?n={n}"), body).await;
        assert_eq!(
            (got.status, got.upstream.as_str()),
            (StatusCode::OK, "live")
        );
    }
    for n in 0..10 {
        let got = send(&c, p.addr, "GET", &format!("/items/{n}"), Bytes::new()).await;
        assert_eq!(
            (got.status, got.upstream.as_str()),
            (StatusCode::OK, "live")
        );
    }
    eventually("30 answered copies", || {
        p.proxy.mirror_counts(0).unwrap().answered == 30
    })
    .await;
    let counts = p.proxy.mirror_counts(0).unwrap();
    assert_eq!((counts.started, counts.failed, counts.aborted), (30, 0, 0));
    assert_eq!(p.proxy.mirrors_in_flight(0), Some(0));

    // The shadow cluster's balancer spread the copies over both endpoints.
    let (seen_a, seen_b) = (a.seen(), b.seen());
    assert_eq!((seen_a.len(), seen_b.len()), (15, 15));
    let mut seen: Vec<Copy> = seen_a.into_iter().chain(seen_b).collect();
    seen.sort_by(|x, y| x.target.cmp(&y.target));
    let mut want: Vec<(String, String, Bytes)> = (0..20)
        .map(|n| {
            (
                "POST".to_owned(),
                format!("/orders?n={n}"),
                Bytes::from(format!("order {n}")),
            )
        })
        .chain((0..10).map(|n| ("GET".to_owned(), format!("/items/{n}"), Bytes::new())))
        .collect();
    want.sort_by(|x, y| x.1.cmp(&y.1));
    let got: Vec<(String, String, Bytes)> = seen
        .iter()
        .map(|s| (s.method.clone(), s.target.clone(), s.body.clone()))
        .collect();
    assert_eq!(got, want);
    for s in &seen {
        assert_eq!(s.host, "app.example.com-shadow");
        assert!(!s.request_id.is_empty(), "{s:?}");
    }
    // Each copy carries its own request's ID.
    let ids: std::collections::HashSet<&str> = seen.iter().map(|s| s.request_id.as_str()).collect();
    assert_eq!(ids.len(), 30);
}

#[tokio::test]
async fn the_host_suffix_can_be_turned_off() {
    let live = listen(Arc::new(Fake::new("live"))).await;
    let shadow = Arc::new(Shadow::default());
    let addr = listen(Arc::clone(&shadow)).await;
    let p = start(&config(&live, &[&addr], r#","shadow_host_suffix":false"#)).await;
    let got = send(&client(), p.addr, "PUT", "/x", Bytes::from_static(b"v")).await;
    assert_eq!(got.status, StatusCode::OK);
    eventually("the copy", || shadow.seen().len() == 1).await;
    let copy = &shadow.seen()[0];
    assert_eq!(
        (copy.host.as_str(), copy.body.as_ref()),
        ("app.example.com", &b"v"[..])
    );
}

#[tokio::test]
async fn a_sampled_mirror_copies_its_share() {
    let live = listen(Arc::new(Fake::new("live"))).await;
    let shadow = Arc::new(Shadow::default());
    let addr = listen(Arc::clone(&shadow)).await;
    let p = start(&config(&live, &[&addr], r#","sample_per_million":250000"#)).await;
    let c = client();
    const N: u64 = 2_000;
    for n in 0..N {
        let got = send(&c, p.addr, "GET", &format!("/r{n}"), Bytes::new()).await;
        assert_eq!(got.status, StatusCode::OK);
    }
    eventually("every sampled copy answered", || {
        let c = p.proxy.mirror_counts(0).unwrap();
        c.answered == c.started
    })
    .await;
    let counts = p.proxy.mirror_counts(0).unwrap();
    assert_eq!(counts.started + counts.sampled_out, N);
    // 25% of 2,000 is 500 with a standard deviation of about 19.
    assert!((420..=580).contains(&counts.started), "{counts:?}");
    assert_eq!(shadow.seen().len() as u64, counts.started);
}

#[tokio::test]
async fn a_body_over_the_cap_is_not_copied() {
    let live = listen(Arc::new(Fake::new("live"))).await;
    let shadow = Arc::new(Shadow::default());
    let addr = listen(Arc::clone(&shadow)).await;
    let p = start(&config(&live, &[&addr], r#","max_body_bytes":16"#)).await;
    let c = client();
    let big = send(&c, p.addr, "POST", "/big", Bytes::from(vec![b'x'; 100])).await;
    let small = send(&c, p.addr, "POST", "/small", Bytes::from_static(b"ok")).await;
    assert_eq!((big.status, small.status), (StatusCode::OK, StatusCode::OK));
    eventually("the small copy", || {
        p.proxy.mirror_counts(0).unwrap().answered == 1
    })
    .await;
    let counts = p.proxy.mirror_counts(0).unwrap();
    assert_eq!((counts.too_large, counts.started), (1, 1));
    let seen = shadow.seen();
    assert_eq!(
        (seen.len(), seen[0].target.as_str(), seen[0].body.as_ref()),
        (1, "/small", &b"ok"[..])
    );
}

/// A shadow that accepts and never answers holds `max_in_flight` copies
/// until their deadline, ten seconds away, and every primary, body and
/// all, is answered at once all the same.
#[tokio::test]
async fn a_stalled_shadow_never_delays_the_primary() {
    let live = listen(Arc::new(Fake::new("live"))).await;
    let shadow = stalled().await;
    let p = start(&config(
        &live,
        &[&shadow],
        r#","timeout":"10s","max_in_flight":4,"max_body_bytes":65536"#,
    ))
    .await;
    let c = client();
    let body = Bytes::from(vec![b'b'; 32 << 10]);
    for n in 0..40 {
        let got = send(&c, p.addr, "POST", &format!("/slow/{n}"), body.clone()).await;
        assert_eq!(
            (got.status, got.upstream.as_str()),
            (StatusCode::OK, "live")
        );
        assert!(
            got.took < Duration::from_secs(2),
            "request {n} took {:?}",
            got.took
        );
    }
    let counts = p.proxy.mirror_counts(0).unwrap();
    assert_eq!((counts.started, counts.overflow), (4, 36), "{counts:?}");
    assert_eq!((counts.answered, counts.timed_out), (0, 0));
    assert_eq!(p.proxy.mirrors_in_flight(0), Some(4));
}

#[tokio::test]
async fn a_dead_shadow_is_counted_and_the_primary_answers() {
    let live = listen(Arc::new(Fake::new("live"))).await;
    let shadow = dead().await;
    let p = start(&config(&live, &[&shadow], "")).await;
    let c = client();
    for n in 0..10 {
        let got = send(&c, p.addr, "POST", &format!("/d/{n}"), Bytes::from("x")).await;
        assert_eq!(
            (got.status, got.upstream.as_str()),
            (StatusCode::OK, "live")
        );
    }
    eventually("10 failed copies", || {
        p.proxy.mirror_counts(0).unwrap().failed == 10
    })
    .await;
    assert_eq!(p.proxy.mirror_counts(0).unwrap().answered, 0);
}

#[tokio::test]
async fn a_reload_keeps_the_counts_of_an_unchanged_mirror() {
    let live = listen(Arc::new(Fake::new("live"))).await;
    let shadow = Arc::new(Shadow::default());
    let addr = listen(Arc::clone(&shadow)).await;
    let cfg = |extra: &str| Config::from_json(config(&live, &[&addr], extra).as_bytes()).unwrap();
    let p = start(&config(&live, &[&addr], "")).await;
    let c = client();
    for _ in 0..3 {
        send(&c, p.addr, "GET", "/", Bytes::new()).await;
    }
    eventually("3 copies", || {
        p.proxy.mirror_counts(0).unwrap().answered == 3
    })
    .await;

    p.proxy.reload(&cfg("")).unwrap();
    assert_eq!(p.proxy.mirror_counts(0).unwrap().answered, 3);
    send(&c, p.addr, "GET", "/", Bytes::new()).await;
    eventually("a fourth copy", || {
        p.proxy.mirror_counts(0).unwrap().answered == 4
    })
    .await;

    // A changed mirror starts afresh, and a route without one has none.
    p.proxy.reload(&cfg(r#","sample_per_million":0"#)).unwrap();
    assert_eq!(p.proxy.mirror_counts(0).unwrap().started, 0);
    send(&c, p.addr, "GET", "/", Bytes::new()).await;
    assert_eq!(p.proxy.mirror_counts(0).unwrap().sampled_out, 1);
    let plain = format!(
        r#"{{"listen":"127.0.0.1:0","routes":[{{"cluster":"live"}}],
            "clusters":[{{"name":"live","endpoints":[{{"address":"{live}"}}]}}]}}"#
    );
    p.proxy
        .reload(&Config::from_json(plain.as_bytes()).unwrap())
        .unwrap();
    assert_eq!(p.proxy.mirror_counts(0), None);
    assert_eq!(p.proxy.mirrors_in_flight(0), None);
    let got = send(&c, p.addr, "GET", "/", Bytes::new()).await;
    assert_eq!(got.status, StatusCode::OK);
    let by_target: HashMap<String, usize> =
        shadow.seen().iter().fold(HashMap::new(), |mut m, s| {
            *m.entry(s.target.clone()).or_default() += 1;
            m
        });
    assert_eq!(by_target.get("/"), Some(&4));
}

/// A shadow cluster that discovery fills: copies fail while it has no
/// endpoint, then follow the endpoints the file gives, under the same
/// mirror and counts.
#[tokio::test]
async fn copies_follow_the_shadow_cluster_discovery_gives() {
    let live = listen(Arc::new(Fake::new("live"))).await;
    let (a, b) = (Arc::new(Shadow::default()), Arc::new(Shadow::default()));
    let (a_addr, b_addr) = (listen(Arc::clone(&a)).await, listen(Arc::clone(&b)).await);
    let dir = std::env::temp_dir().join(format!(
        "edgefront-mirroring-discovery-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("shadow.json");
    let write = |addr: &str| {
        let tmp = file.with_extension("tmp");
        let doc = format!(r#"{{"endpoints":[{{"address":"{addr}","ready":true}}]}}"#);
        std::fs::write(&tmp, doc).unwrap();
        std::fs::rename(&tmp, &file).unwrap();
    };
    let cfg = format!(
        r#"{{"listen":"127.0.0.1:0",
            "routes":[{{"path_prefix":"/","cluster":"live","mirror":{{"cluster":"shadow"}}}}],
            "clusters":[{{"name":"live","endpoints":[{{"address":"{live}"}}]}},
                        {{"name":"shadow","endpoints":[],"discovery":{{"sources":[{{"file":"{}"}}]}}}}]}}"#,
        file.display()
    );
    let p = start(&cfg).await;
    let (stop_checks, checks_stopped) = oneshot::channel::<()>();
    let checks = Arc::clone(&p.proxy);
    tokio::spawn(async move {
        checks
            .run_checks(async move {
                let _ = checks_stopped.await;
            })
            .await;
    });
    let c = client();

    // Nothing discovered: the copy fails, the primary does not.
    let got = send(&c, p.addr, "GET", "/none", Bytes::new()).await;
    assert_eq!(
        (got.status, got.upstream.as_str()),
        (StatusCode::OK, "live")
    );
    eventually("a failed copy", || {
        p.proxy.mirror_counts(0).unwrap().failed == 1
    })
    .await;

    write(&a_addr);
    until_copied(&c, p.addr, "/a", &a).await;
    write(&b_addr);
    until_copied(&c, p.addr, "/b", &b).await;
    // One mirror's counts all along: the failures from before discovery
    // are counted beside the copies answered after it.
    eventually("every copy settled", || {
        p.proxy.mirrors_in_flight(0) == Some(0)
    })
    .await;
    let counts = p.proxy.mirror_counts(0).unwrap();
    assert!(counts.failed >= 1 && counts.answered >= 2, "{counts:?}");
    assert_eq!(
        counts.started,
        counts.answered + counts.failed,
        "{counts:?}"
    );
    drop(stop_checks);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Sends `GET path` until `shadow` has seen a copy, each request awaited.
async fn until_copied(c: &Http, addr: SocketAddr, path: &str, shadow: &Shadow) {
    for _ in 0..500 {
        let got = send(c, addr, "GET", path, Bytes::new()).await;
        assert_eq!(got.status, StatusCode::OK);
        if !shadow.seen().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no copy of {path} reached the shadow");
}
