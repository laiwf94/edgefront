//! Mirroring over real connections: copies sent through a cluster's
//! [`Upstream`] to a shadow listening on a socket, beside primaries sent
//! to their own origin, and a shadow that never answers holding every
//! mirror while every primary completes.

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use bytes::Bytes;
use edgefront_core::body::{self, Body};
use edgefront_core::config::UpstreamProtocol;
use edgefront_core::http1::ClientLimits;
use edgefront_core::listener::{Handler, ServerLimits, serve};
use edgefront_proxy::balancer::rng::SplitMix64;
use edgefront_proxy::fakeupstream::{Server, Settings};
use edgefront_proxy::mirror::{EndpointTarget, Mirror, MirrorPolicy, Tee};
use edgefront_proxy::protocol::Upstream;
use http::header::{self, HeaderValue};
use http::uri::Authority;
use http::{Method, Request, Response, StatusCode, Uri};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use tokio::net::TcpListener;

async fn start<H: Handler>(h: Arc<H>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let limits = ServerLimits {
        drain_timeout: Duration::from_millis(100),
        ..ServerLimits::default()
    };
    tokio::spawn(serve(listener, h, limits, std::future::pending::<()>()));
    addr
}

/// A shadow that records the host and body of every copy.
#[derive(Default)]
struct Shadow {
    seen: Mutex<Vec<(String, Bytes)>>,
}

impl Handler for Shadow {
    type Body = Full<Bytes>;

    async fn call(self: Arc<Self>, req: Request<Incoming>, _: SocketAddr) -> Response<Full<Bytes>> {
        let host = req
            .headers()
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let body = req.into_body().collect().await.unwrap().to_bytes();
        self.seen.lock().unwrap().push((host, body));
        Response::new(Full::new(Bytes::from_static(b"shadow")))
    }
}

fn upstream() -> Arc<Upstream> {
    Arc::new(Upstream::new(
        UpstreamProtocol::Http1,
        &ClientLimits::default(),
        None,
    ))
}

fn authority(addr: SocketAddr) -> Authority {
    Authority::try_from(addr.to_string()).unwrap()
}

/// A client's POST, as the primary path would forward it.
fn post(n: usize) -> Request<Body> {
    let payload = format!("request {n}");
    Request::builder()
        .method(Method::POST)
        .uri("/orders?n=1")
        .header(header::HOST, "shop.example:8080")
        .header(header::CONTENT_LENGTH, payload.len())
        .body(body::full(payload))
        .unwrap()
}

/// Sends the teed request to the primary origin and reads its answer.
async fn primary(
    up: &Upstream,
    origin: SocketAddr,
    req: Request<Tee<Body>>,
) -> (StatusCode, Bytes) {
    let pq = req.uri().path_and_query().unwrap().as_str().to_owned();
    let mut req = req.map(|b| b.boxed());
    *req.uri_mut() = Uri::try_from(format!("http://{origin}{pq}")).unwrap();
    let (resp, _) = up.send(req).await.unwrap();
    let status = resp.status();
    (status, resp.into_body().collect().await.unwrap().to_bytes())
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
async fn copies_reach_the_shadow_with_its_host_and_the_whole_body() {
    let origin = Arc::new(Server::new("primary"));
    let origin_addr = start(Arc::clone(&origin)).await;
    let shadow = Arc::new(Shadow::default());
    let shadow_addr = start(Arc::clone(&shadow)).await;

    let up = upstream();
    let target = Arc::new(EndpointTarget::new(Arc::clone(&up), authority(shadow_addr)));
    let mirror = Mirror::new(
        MirrorPolicy::default(),
        target,
        Arc::new(SplitMix64::new(1)),
    )
    .unwrap();

    for n in 0..20 {
        let (status, body) = primary(&up, origin_addr, mirror.tee(post(n))).await;
        assert_eq!(status, StatusCode::OK);
        assert!(body.starts_with(b"{\"method\":\"POST\""), "{body:?}");
    }
    eventually("20 answered mirrors", || {
        mirror.stats().counts().answered == 20
    })
    .await;
    assert_eq!(origin.counts().0, 20);
    let mut seen = shadow.seen.lock().unwrap().clone();
    seen.sort_by(|a, b| a.1.len().cmp(&b.1.len()).then(a.1.cmp(&b.1)));
    let mut want: Vec<_> = (0..20)
        .map(|n| {
            (
                "shop.example-shadow:8080".to_owned(),
                Bytes::from(format!("request {n}")),
            )
        })
        .collect();
    want.sort_by(|a, b| a.1.len().cmp(&b.1.len()).then(a.1.cmp(&b.1)));
    assert_eq!(seen, want);
    let c = mirror.stats().counts();
    assert_eq!((c.started, c.failed, c.timed_out), (20, 0, 0));
}

#[tokio::test]
async fn a_shadow_that_never_answers_never_holds_up_a_primary() {
    let origin = Arc::new(Server::new("primary"));
    let origin_addr = start(Arc::clone(&origin)).await;
    let shadow = Arc::new(Server::new("shadow"));
    shadow.set(Settings {
        blackhole: true,
        ..Settings::default()
    });
    let shadow_addr = start(Arc::clone(&shadow)).await;

    let up = upstream();
    let target = Arc::new(EndpointTarget::new(Arc::clone(&up), authority(shadow_addr)));
    let mirror = Mirror::new(
        MirrorPolicy {
            // Far beyond the test: no mirror ends by its deadline here.
            timeout: Duration::from_secs(120),
            max_in_flight: 32,
            ..MirrorPolicy::default()
        },
        target,
        Arc::new(SplitMix64::new(2)),
    )
    .unwrap();

    // 50 primaries, one after another, each answered while the shadow
    // holds every copy it has been sent.
    for n in 0..50 {
        let (status, _) = primary(&up, origin_addr, mirror.tee(post(n))).await;
        assert_eq!(status, StatusCode::OK);
    }
    assert_eq!(origin.counts().0, 50);
    let c = mirror.stats().counts();
    assert_eq!((c.started, c.overflow), (32, 18), "{c:?}");
    assert_eq!((c.answered, c.failed, c.timed_out), (0, 0, 0), "{c:?}");
    assert_eq!(mirror.in_flight(), 32);
    eventually("the shadow holding 32 copies", || shadow.counts().2 == 32).await;

    // Releasing the shadow ends every mirror and frees their places.
    shadow.close();
    eventually("every mirror to end", || mirror.in_flight() == 0).await;
    let c = mirror.stats().counts();
    assert_eq!(c.answered + c.failed, 32, "{c:?}");

    // A new primary is mirrored again, to a shadow that answers now.
    shadow.set(Settings::default());
    let mut req = post(99);
    req.headers_mut()
        .insert("x-after", HeaderValue::from_static("1"));
    let (status, _) = primary(&up, origin_addr, mirror.tee(req)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(mirror.stats().counts().started, 33);
}
