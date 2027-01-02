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

/// An address that refuses connections: a socket bound to a free port and
/// never listening, so a connect gets a reset. The socket holds the port for
/// as long as the test keeps it, so a server another test starts meanwhile
/// cannot be given the same port, as it could once a listener was dropped.
struct Dead {
    addr: String,
    _socket: tokio::net::TcpSocket,
}

impl std::fmt::Display for Dead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.addr)
    }
}

impl std::ops::Deref for Dead {
    type Target = str;
    fn deref(&self) -> &str {
        &self.addr
    }
}

async fn dead() -> Dead {
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let addr = socket.local_addr().unwrap().to_string();
    Dead {
        addr,
        _socket: socket,
    }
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
    // One after another: each copy is answered before the next request,
    // since each copy runs as a task of its own, not the test's.
    for n in 1..=3 {
        send(&c, p.addr, "GET", "/", Bytes::new()).await;
        eventually("the copy", || {
            p.proxy.mirror_counts(0).unwrap().answered == n
        })
        .await;
    }

    // Copies sent one after another share one connection of the mirror's.
    let s = p.proxy.shadow_counts(0).unwrap();
    assert_eq!((s.opened, s.reused), (1, 2), "{s:?}");

    p.proxy.reload(&cfg("")).unwrap();
    assert_eq!(p.proxy.mirror_counts(0).unwrap().answered, 3);
    send(&c, p.addr, "GET", "/", Bytes::new()).await;
    eventually("a fourth copy", || {
        p.proxy.mirror_counts(0).unwrap().answered == 4
    })
    .await;
    // The reload kept the mirror's connections too.
    let s = p.proxy.shadow_counts(0).unwrap();
    assert_eq!((s.opened, s.reused), (1, 3), "{s:?}");

    // A changed mirror starts afresh, and a route without one has none.
    p.proxy.reload(&cfg(r#","sample_per_million":0"#)).unwrap();
    assert_eq!(p.proxy.mirror_counts(0).unwrap().started, 0);
    assert_eq!(p.proxy.shadow_counts(0).unwrap().opened, 0);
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

/// A shadow that counts the connections it accepts and the copies it
/// receives, and answers each copy 500 after `delay`, over HTTP/1.1 or,
/// with `h2`, HTTP/2 with prior knowledge.
struct Counting {
    addr: String,
    connections: Arc<std::sync::atomic::AtomicUsize>,
    copies: Arc<std::sync::atomic::AtomicUsize>,
    /// Copies whose stream the proxy reset, or whose connection it closed,
    /// before the answer.
    cancelled: Arc<std::sync::atomic::AtomicUsize>,
}

impl Counting {
    async fn start(delay: Duration, h2: bool) -> Counting {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let connections = Arc::new(AtomicUsize::new(0));
        let copies = Arc::new(AtomicUsize::new(0));
        let cancelled = Arc::new(AtomicUsize::new(0));
        let (conns, seen, gone) = (
            Arc::clone(&connections),
            Arc::clone(&copies),
            Arc::clone(&cancelled),
        );
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                conns.fetch_add(1, Ordering::SeqCst);
                let (seen, gone) = (Arc::clone(&seen), Arc::clone(&gone));
                tokio::spawn(async move {
                    let service = hyper::service::service_fn(move |req: Request<Incoming>| {
                        let (seen, gone) = (Arc::clone(&seen), Arc::clone(&gone));
                        async move {
                            seen.fetch_add(1, Ordering::SeqCst);
                            let _ = req.into_body().collect().await;
                            // Counted as cancelled unless the answer is
                            // reached: hyper drops this future when the
                            // stream is reset or the connection closes.
                            struct Cancel(Arc<AtomicUsize>, bool);
                            impl Drop for Cancel {
                                fn drop(&mut self) {
                                    if !self.1 {
                                        self.0.fetch_add(1, Ordering::SeqCst);
                                    }
                                }
                            }
                            let mut guard = Cancel(gone, false);
                            tokio::time::sleep(delay).await;
                            guard.1 = true;
                            let mut resp = Response::new(Full::new(Bytes::from_static(b"late")));
                            *resp.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
                            Ok::<_, std::convert::Infallible>(resp)
                        }
                    });
                    let io = hyper_util::rt::TokioIo::new(stream);
                    if h2 {
                        let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                            .serve_connection(io, service)
                            .await;
                    } else {
                        let _ = hyper::server::conn::http1::Builder::new()
                            .serve_connection(io, service)
                            .await;
                    }
                });
            }
        });
        Counting {
            addr,
            connections,
            copies,
            cancelled,
        }
    }

    fn connections(&self) -> usize {
        self.connections.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn copies(&self) -> usize {
        self.copies.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn cancelled(&self) -> usize {
        self.cancelled.load(std::sync::atomic::Ordering::SeqCst)
    }
}

/// An HTTP/1.1 shadow slower than the mirror's timeout: the copies hold
/// at most `max_connections` connections, a copy that finds them all
/// busy is refused at once without connecting, and a copy that timed out
/// keeps its connection for the late answer, which the next copies reuse
/// instead of connecting again. Every primary is answered at once.
#[tokio::test]
async fn a_slow_http1_shadow_keeps_a_bounded_set_of_connections() {
    let live = listen(Arc::new(Fake::new("live"))).await;
    let shadow = Counting::start(Duration::from_millis(400), false).await;
    let p = start(&config(
        &live,
        &[&shadow.addr],
        r#","timeout":"100ms","max_connections":3"#,
    ))
    .await;
    let c = client();
    let round = |n: usize| {
        let (c, addr) = (c.clone(), p.addr);
        async move {
            for i in 0..n {
                let got = send(&c, addr, "GET", &format!("/r/{i}"), Bytes::new()).await;
                assert_eq!(
                    (got.status, got.upstream.as_str()),
                    (StatusCode::OK, "live")
                );
                assert!(got.took < Duration::from_secs(1), "{:?}", got.took);
            }
        }
    };
    round(20).await;
    let counts = p.proxy.mirror_counts(0).unwrap();
    assert_eq!((counts.started, counts.refused), (3, 17), "{counts:?}");
    eventually("3 copies at the shadow", || shadow.copies() == 3).await;
    assert_eq!(shadow.connections(), 3);
    // The copies time out at 100 ms but keep their connections until the
    // shadow answers at 400 ms; until then every copy is still refused.
    eventually("3 timed out", || {
        p.proxy.mirror_counts(0).unwrap().timed_out == 3
    })
    .await;
    round(5).await;
    let counts = p.proxy.mirror_counts(0).unwrap();
    assert_eq!((counts.started, counts.refused), (3, 22), "{counts:?}");
    // Once the late answers are read, the connections are idle again and
    // the next copies reuse them.
    tokio::time::sleep(Duration::from_millis(500)).await;
    round(3).await;
    eventually("6 copies at the shadow", || shadow.copies() == 6).await;
    let s = p.proxy.shadow_counts(0).unwrap();
    assert_eq!((s.opened, s.reused), (3, 3), "{s:?}");
    assert_eq!(shadow.connections(), 3);
    assert_eq!(shadow.cancelled(), 0, "no connection was closed early");
    let counts = p.proxy.mirror_counts(0).unwrap();
    assert_eq!(counts.started, 6, "{counts:?}");
}

/// A copy whose answer is later than the mirror's timeout and its linger
/// closes its HTTP/1.1 connection, freeing its place for a new one.
#[tokio::test]
async fn a_shadow_later_than_the_linger_closes_the_connection() {
    let live = listen(Arc::new(Fake::new("live"))).await;
    // Later than 100 ms plus the five-second linger.
    let shadow = Counting::start(Duration::from_secs(30), false).await;
    let p = start(&config(
        &live,
        &[&shadow.addr],
        r#","timeout":"100ms","max_connections":1"#,
    ))
    .await;
    let c = client();
    send(&c, p.addr, "GET", "/one", Bytes::new()).await;
    eventually("one copy", || shadow.copies() == 1).await;
    send(&c, p.addr, "GET", "/refused", Bytes::new()).await;
    assert_eq!(p.proxy.mirror_counts(0).unwrap().refused, 1);
    eventually("the connection closed after the linger", || {
        shadow.cancelled() == 1
    })
    .await;
    send(&c, p.addr, "GET", "/two", Bytes::new()).await;
    eventually("a second copy on a new connection", || {
        shadow.copies() == 2 && shadow.connections() == 2
    })
    .await;
    assert_eq!(p.proxy.shadow_counts(0).unwrap().opened, 2);
}

/// An HTTP/2 shadow slower than the mirror's timeout: every copy is
/// sent, each late one has its stream reset at the deadline, and they
/// all share the cluster's few connections instead of opening one each.
#[tokio::test]
async fn a_slow_http2_shadow_resets_late_streams_on_shared_connections() {
    let live = listen(Arc::new(Fake::new("live"))).await;
    let shadow = Counting::start(Duration::from_secs(5), true).await;
    let cfg = format!(
        r#"{{"listen":"127.0.0.1:0",
            "routes":[{{"path_prefix":"/","cluster":"live","mirror":{{"cluster":"shadow","timeout":"100ms"}}}}],
            "clusters":[{{"name":"live","endpoints":[{{"address":"{live}"}}]}},
                        {{"name":"shadow","protocol":"http2","endpoints":[{{"address":"{}"}}]}}]}}"#,
        shadow.addr
    );
    let p = start(&cfg).await;
    let c = client();
    for i in 0..30 {
        let got = send(&c, p.addr, "GET", &format!("/h2/{i}"), Bytes::new()).await;
        assert_eq!(
            (got.status, got.upstream.as_str()),
            (StatusCode::OK, "live")
        );
        assert!(got.took < Duration::from_secs(1), "{:?}", got.took);
    }
    eventually("30 copies timed out", || {
        p.proxy.mirror_counts(0).unwrap().timed_out == 30
    })
    .await;
    eventually("30 streams reset", || shadow.cancelled() == 30).await;
    for i in 0..30 {
        send(&c, p.addr, "GET", &format!("/again/{i}"), Bytes::new()).await;
    }
    eventually("60 streams reset", || shadow.cancelled() == 60).await;
    let counts = p.proxy.mirror_counts(0).unwrap();
    assert_eq!((counts.started, counts.refused), (60, 0), "{counts:?}");
    assert_eq!(shadow.copies(), 60);
    // The pool's three connections at most, for sixty copies.
    assert!(shadow.connections() <= 3, "{}", shadow.connections());
    assert_eq!(p.proxy.shadow_counts(0), None);
}

/// Sends `n` GETs at once, each to its own path under `prefix`, and
/// returns their answers.
async fn send_many(c: &Http, addr: SocketAddr, prefix: &str, n: usize) -> Vec<Answer> {
    let mut sends = tokio::task::JoinSet::new();
    for i in 0..n {
        let c = c.clone();
        let target = format!("{prefix}/{i}");
        sends.spawn(async move { send(&c, addr, "GET", &target, Bytes::new()).await });
    }
    sends.join_all().await
}

/// Copies with no body are gathered per shadow endpoint and sent
/// pipelined, fewer batches than copies, each reaching the shadow as the
/// copy alone would; a copy with a body still goes alone.
#[tokio::test]
async fn gathered_copies_reach_the_shadow_in_batches() {
    let live = listen(Arc::new(Fake::new("live"))).await;
    let shadow = Arc::new(Shadow::default());
    let addr = listen(Arc::clone(&shadow)).await;
    let p = start(&config(
        &live,
        &[&addr],
        r#","batch":{"max_batch":4,"window":"50ms"}"#,
    ))
    .await;
    let c = client();
    for got in send_many(&c, p.addr, "/g", 32).await {
        assert_eq!(
            (got.status, got.upstream.as_str()),
            (StatusCode::OK, "live")
        );
    }
    let got = send(&c, p.addr, "POST", "/with-body", Bytes::from_static(b"abc")).await;
    assert_eq!(got.status, StatusCode::OK);
    eventually("33 answered copies", || {
        p.proxy.mirror_counts(0).unwrap().answered == 33
    })
    .await;
    let counts = p.proxy.mirror_counts(0).unwrap();
    assert_eq!(
        (counts.started, counts.gathered, counts.failed, counts.lost),
        (33, 32, 0, 0),
        "{counts:?}"
    );
    let batches = p.proxy.shadow_counts(0).unwrap().batches;
    assert!(
        (8..32).contains(&batches),
        "{batches} batches for 32 copies"
    );
    assert_eq!(p.proxy.mirrors_in_flight(0), Some(0));

    let seen = shadow.seen();
    assert_eq!(seen.len(), 33);
    for s in &seen {
        assert_eq!(s.host, "app.example.com-shadow", "{s:?}");
        assert!(!s.request_id.is_empty(), "{s:?}");
    }
    let ids: std::collections::HashSet<&str> = seen.iter().map(|s| s.request_id.as_str()).collect();
    assert_eq!(ids.len(), 33);
    let mut gets: Vec<&str> = seen
        .iter()
        .filter(|s| s.method == "GET")
        .map(|s| s.target.as_str())
        .collect();
    gets.sort_unstable();
    let mut want: Vec<String> = (0..32).map(|i| format!("/g/{i}")).collect();
    want.sort_unstable();
    assert_eq!(gets, want);
    assert!(
        seen.iter()
            .any(|s| s.method == "POST" && s.body == Bytes::from_static(b"abc"))
    );
}

/// A shadow that answers the first request on a connection, asks to
/// close and closes, as one that does not take pipelined requests does.
async fn one_per_connection() -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    tokio::spawn(async move {
        while let Ok((mut tcp, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                while let Ok(n) = tcp.read(&mut chunk).await {
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        let _ = tcp
                            .write_all(
                                b"HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: 0\r\n\r\n",
                            )
                            .await;
                        return;
                    }
                }
            });
        }
    });
    addr
}

/// With copies gathered, a shadow that stalls, refuses connections or
/// takes one request a connection never delays a primary; each costs the
/// counts it should.
#[tokio::test]
async fn a_slow_dead_or_non_pipelining_shadow_never_delays_a_gathered_primary() {
    let live = listen(Arc::new(Fake::new("live"))).await;
    let c = client();
    let fast = |answers: &[Answer]| {
        for (i, got) in answers.iter().enumerate() {
            assert_eq!(
                (got.status, got.upstream.as_str()),
                (StatusCode::OK, "live")
            );
            assert!(
                got.took < Duration::from_secs(2),
                "request {i} took {:?}",
                got.took
            );
        }
    };

    // Stalled, with one connection: the first batch holds it until the
    // ten-second deadline, and every copy after it is refused at once.
    let stalled = stalled().await;
    let p = start(&config(
        &live,
        &[&stalled],
        r#","timeout":"10s","max_connections":1,"batch":{"max_batch":4,"window":"50ms"}"#,
    ))
    .await;
    fast(&send_many(&c, p.addr, "/stalled", 4).await);
    eventually("the first batch sent", || {
        p.proxy.shadow_counts(0).unwrap().batches == 1
    })
    .await;
    for n in 0..36 {
        fast(&[send(
            &c,
            p.addr,
            "GET",
            &format!("/stalled/more/{n}"),
            Bytes::new(),
        )
        .await]);
    }
    let counts = p.proxy.mirror_counts(0).unwrap();
    assert_eq!((counts.started, counts.refused), (4, 36), "{counts:?}");
    assert_eq!((counts.answered, counts.timed_out), (0, 0));
    assert_eq!(p.proxy.mirrors_in_flight(0), Some(4));

    // Refusing connections: every batch fails, and its copies with it.
    let dead = dead().await;
    let p = start(&config(
        &live,
        &[&dead],
        r#","batch":{"max_batch":4,"window":"5ms"}"#,
    ))
    .await;
    fast(&send_many(&c, p.addr, "/dead", 20).await);
    eventually("20 failed copies", || {
        p.proxy.mirror_counts(0).unwrap().failed == 20
    })
    .await;
    assert_eq!(p.proxy.mirror_counts(0).unwrap().answered, 0);

    // One request a connection: each batch's first copy is answered and
    // the rest are lost.
    let single = one_per_connection().await;
    let p = start(&config(
        &live,
        &[&single],
        r#","batch":{"max_batch":4,"window":"50ms"}"#,
    ))
    .await;
    fast(&send_many(&c, p.addr, "/single", 16).await);
    eventually("16 copies told", || {
        let m = p.proxy.mirror_counts(0).unwrap();
        m.answered + m.lost == 16
    })
    .await;
    let counts = p.proxy.mirror_counts(0).unwrap();
    let batches = p.proxy.shadow_counts(0).unwrap().batches;
    assert_eq!(counts.answered, batches, "{counts:?}");
    assert!(counts.lost > 0, "{counts:?}");
    assert_eq!(p.proxy.mirrors_in_flight(0), Some(0));
}
