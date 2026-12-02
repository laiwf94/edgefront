//! Routes with request matchers and weighted splits on the proxy's request
//! path, over real TCP: header, method and query routes beside steer's
//! prefix routes, a weighted canary holding its share, cohorts that stay
//! put through a reload that grows the canary, and a cohort keyed on the
//! client address the forwarding headers give.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use edgefront_core::clock::MonotonicClock;
use edgefront_core::config::Config;
use edgefront_core::listener::{ServerLimits, serve};
use edgefront_proxy::balancer::rng::SplitMix64;
use edgefront_proxy::fakeupstream::Server as Fake;
use edgefront_proxy::server::Proxy;
use http::{Request, StatusCode};
use http_body_util::{BodyExt, Full};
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

/// A fake upstream named `name` on a free port.
async fn upstream(name: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let limits = ServerLimits {
        drain_timeout: Duration::from_millis(100),
        ..ServerLimits::default()
    };
    tokio::spawn(serve(
        listener,
        Arc::new(Fake::new(name)),
        limits,
        std::future::pending::<()>(),
    ));
    addr
}

/// A config with one cluster per `(name, address)` and `routes`.
fn config(clusters: &[(&str, &str)], routes: &str, top: &str) -> String {
    let clusters: Vec<String> = clusters
        .iter()
        .map(|(n, a)| format!(r#"{{"name":"{n}","endpoints":[{{"address":"{a}"}}]}}"#))
        .collect();
    format!(
        r#"{{"listen":"127.0.0.1:0",{top}"routes":[{routes}],"clusters":[{}]}}"#,
        clusters.join(",")
    )
}

type Http = Client<HttpConnector, Full<Bytes>>;

fn client() -> Http {
    Client::builder(TokioExecutor::new()).build_http()
}

/// Sends a request and returns its status and the upstream that answered
/// (empty when the proxy answered itself).
async fn send(
    c: &Http,
    addr: SocketAddr,
    method: &str,
    target: &str,
    headers: &[(&str, &str)],
) -> (StatusCode, String) {
    let mut req = Request::builder()
        .method(method)
        .uri(format!("http://{addr}{target}"))
        .header("host", "app.example.com");
    for (k, v) in headers {
        req = req.header(*k, *v);
    }
    let resp = c.request(req.body(Full::default()).unwrap()).await.unwrap();
    let status = resp.status();
    let name = resp
        .headers()
        .get("x-upstream")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_owned();
    resp.into_body().collect().await.unwrap();
    (status, name)
}

/// A method, a target, headers, and the status and upstream expected.
type Case<'a> = (
    &'a str,
    &'a str,
    &'a [(&'a str, &'a str)],
    StatusCode,
    &'a str,
);

#[tokio::test]
async fn matchers_route_beside_steer_prefixes() {
    let (web, api, beta, admin) = (
        upstream("web").await,
        upstream("api").await,
        upstream("beta").await,
        upstream("admin").await,
    );
    // The catch-all comes first in the file: steer's longest prefix still
    // wins over it, and routes on one prefix keep their order.
    let cfg = config(
        &[
            ("web", &web),
            ("api", &api),
            ("beta", &beta),
            ("admin", &admin),
        ],
        r#"{"path_prefix":"/","cluster":"web"},
           {"path_prefix":"/api/","headers":[{"name":"x-beta","exact":"yes","ignore_case":true}],"cluster":"beta"},
           {"path_prefix":"/api/","query":[{"name":"beta","present":true}],"cluster":"beta"},
           {"path_prefix":"/api/","cluster":"api"},
           {"path_regex":"/admin/[a-z]+","methods":["POST","DELETE"],"cluster":"admin"},
           {"host":"other.example.com","path":"/only","cluster":"admin"}"#,
        "",
    );
    let p = start(&cfg).await;
    let c = client();
    let cases: &[Case] = &[
        ("GET", "/", &[], StatusCode::OK, "web"),
        ("GET", "/api/users", &[], StatusCode::OK, "api"),
        (
            "GET",
            "/api/users",
            &[("x-beta", "YES")],
            StatusCode::OK,
            "beta",
        ),
        ("GET", "/api/users?beta", &[], StatusCode::OK, "beta"),
        ("GET", "/api/users?b%65ta=1", &[], StatusCode::OK, "beta"),
        (
            "GET",
            "/api/users?alpha",
            &[("x-beta", "no")],
            StatusCode::OK,
            "api",
        ),
        ("POST", "/admin/users", &[], StatusCode::OK, "admin"),
        ("GET", "/admin/users", &[], StatusCode::OK, "web"),
        ("DELETE", "/admin/Users", &[], StatusCode::OK, "web"),
        // Cleaned before matching, as steer's prefixes always were.
        ("POST", "/x/../admin/abc", &[], StatusCode::OK, "admin"),
    ];
    for (method, target, headers, status, want) in cases {
        let (got_status, got) = send(&c, p.addr, method, target, headers).await;
        assert_eq!(
            (got_status, got.as_str()),
            (*status, *want),
            "{method} {target}"
        );
    }
    // Another host has only its exact path.
    let req = |path: &str| {
        Request::get(format!("http://{}{path}", p.addr))
            .header("host", "other.example.com")
            .body(Full::default())
            .unwrap()
    };
    let resp = c.request(req("/only")).await.unwrap();
    assert_eq!(resp.headers()["x-upstream"], "admin");
    let resp = c.request(req("/only/")).await.unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn a_weighted_canary_holds_its_share() {
    let (stable, canary) = (upstream("stable").await, upstream("canary").await);
    let cfg = config(
        &[("stable", &stable), ("canary", &canary)],
        r#"{"weighted_clusters":{"clusters":[{"name":"stable","weight":90},{"name":"canary","weight":10}]}}"#,
        "",
    );
    let p = start(&cfg).await;
    let c = client();
    let mut counts: HashMap<String, usize> = HashMap::new();
    const N: usize = 5_000;
    for i in 0..N {
        let (status, name) = send(&c, p.addr, "GET", &format!("/r{i}"), &[]).await;
        assert_eq!(status, StatusCode::OK);
        *counts.entry(name).or_default() += 1;
    }
    let canary = counts.get("canary").copied().unwrap_or(0);
    assert_eq!(counts.get("stable").copied().unwrap_or(0) + canary, N);
    // 10% of 5,000 is 500 with a standard deviation of about 21.
    assert!((430..=570).contains(&canary), "{counts:?}");
}

#[tokio::test]
async fn cohorts_stay_put_while_the_canary_grows() {
    let (stable, canary) = (upstream("stable").await, upstream("canary").await);
    let at = |weight: u32| {
        config(
            &[("stable", &stable), ("canary", &canary)],
            &format!(
                r#"{{"path_prefix":"/","weighted_clusters":{{"clusters":[{{"name":"stable","weight":{}}},{{"name":"canary","weight":{weight}}}],
                    "cohort":{{"header":"x-user"}},"salt":"checkout"}}}}"#,
                100 - weight
            ),
            "",
        )
    };
    let p = start(&at(10)).await;
    let c = client();
    const USERS: usize = 400;
    let mut before = Vec::with_capacity(USERS);
    for u in 0..USERS {
        let user = format!("user-{u}");
        let (_, first) = send(&c, p.addr, "GET", "/", &[("x-user", &user)]).await;
        for _ in 0..3 {
            let (_, again) = send(&c, p.addr, "GET", "/", &[("x-user", &user)]).await;
            assert_eq!(again, first, "{user}");
        }
        before.push(first);
    }
    let in_canary = before.iter().filter(|n| *n == "canary").count();
    assert!((20..=60).contains(&in_canary), "{in_canary} of {USERS}");

    p.proxy
        .reload(&Config::from_json(at(50).as_bytes()).unwrap())
        .unwrap();
    let mut after = 0;
    for (u, was) in before.iter().enumerate() {
        let user = format!("user-{u}");
        let (_, now) = send(&c, p.addr, "GET", "/", &[("x-user", &user)]).await;
        if was == "canary" {
            assert_eq!(now, "canary", "{user} left the canary as it grew");
        }
        after += usize::from(now == "canary");
    }
    assert!((160..=240).contains(&after), "{after} of {USERS}");
}

#[tokio::test]
async fn a_client_address_cohort_follows_the_forwarded_client() {
    let (stable, canary) = (upstream("stable").await, upstream("canary").await);
    let cfg = config(
        &[("stable", &stable), ("canary", &canary)],
        r#"{"weighted_clusters":{"clusters":[{"name":"stable","weight":1},{"name":"canary","weight":1}],
            "cohort":{"client_address":true}}}"#,
        r#""trusted_proxies":["127.0.0.1"],"#,
    );
    let p = start(&cfg).await;
    let c = client();
    let mut seen = HashMap::new();
    for i in 0..64 {
        let client = format!("203.0.113.{i}");
        let (_, first) = send(&c, p.addr, "GET", "/", &[("x-forwarded-for", &client)]).await;
        // An untrusted hop in front of it does not change the client.
        let chain = format!("198.51.100.7, {client}");
        let (_, again) = send(&c, p.addr, "GET", "/", &[("x-forwarded-for", &chain)]).await;
        assert_eq!(first, again, "{client}");
        *seen.entry(first).or_insert(0) += 1;
    }
    // Both clusters get some of the 64 clients.
    assert_eq!(seen.len(), 2, "{seen:?}");
}
