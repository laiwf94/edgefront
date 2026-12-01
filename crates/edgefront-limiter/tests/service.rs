//! The shared decision listener on real sockets: `ShouldRateLimit` from a
//! tonic client over cleartext HTTP/2, the health check and metrics over
//! HTTP/1.1 on the same port, and the same calls over TLS with client
//! certificates, h2 negotiated by ALPN and a required client name.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use edgefront_limiter::descriptor::{DescriptorConfig, DescriptorLimiter};
use edgefront_limiter::service::proto::envoy::extensions::common::ratelimit::v3::{
    RateLimitDescriptor, rate_limit_descriptor,
};
use edgefront_limiter::service::proto::envoy::service::ratelimit::v3::rate_limit_response::Code;
use edgefront_limiter::service::proto::envoy::service::ratelimit::v3::{
    RateLimitRequest, RateLimitResponse,
};
use edgefront_limiter::service::rls::{ProstCodec, RateLimitService, SHOULD_RATE_LIMIT};
use edgefront_limiter::service::{
    DecisionServer, ServiceOptions, TlsFiles, server_limits, tls_acceptor,
};
use http_body_util::{BodyExt, Empty, Full};
use hyper_util::rt::{TokioExecutor, TokioIo};
use prost::Message;
use rustls::crypto::ring;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};
use rustls::{ClientConfig, RootCertStore};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

const CONFIG: &str = "
domain: edge
descriptors:
  - key: path
    value: /login
    rate_limit: {unit: hour, requests_per_unit: 1}
";

fn fixture(name: &str) -> String {
    format!(
        "{}/../edgefront-core/tests/fixtures/tls/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

struct Running {
    addr: SocketAddr,
    server: Arc<DecisionServer>,
    stop: oneshot::Sender<()>,
    done: tokio::task::JoinHandle<edgefront_core::listener::ServeReport>,
}

async fn start(options: ServiceOptions, tls: Option<TlsFiles>) -> Running {
    let cfg = DescriptorConfig::load(&[("edge.yaml", CONFIG)], false).unwrap();
    let rls = RateLimitService::new(Arc::new(DescriptorLimiter::new(cfg, 1 << 10)));
    let server = Arc::new(DecisionServer::new(options).with_frontend(rls));
    let acceptor = tls.map(|f| tls_acceptor(&f).unwrap());
    let socket = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = socket.local_addr().unwrap();
    let (stop, stopped) = oneshot::channel::<()>();
    let done = tokio::spawn(
        server
            .clone()
            .serve(socket, acceptor, server_limits(), async {
                let _ = stopped.await;
            }),
    );
    Running {
        addr,
        server,
        stop,
        done,
    }
}

fn login() -> RateLimitRequest {
    RateLimitRequest {
        domain: "edge".into(),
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

/// A GET over a fresh HTTP/1.1 connection: status and body.
async fn http1_get(addr: SocketAddr, path: &str) -> (u16, String) {
    let tcp = TcpStream::connect(addr).await.unwrap();
    let (mut send, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tcp))
        .await
        .unwrap();
    tokio::spawn(conn);
    let r = send
        .send_request(
            http::Request::get(path)
                .header("host", "decisions")
                .body(Empty::<Bytes>::new())
                .unwrap(),
        )
        .await
        .unwrap();
    let status = r.status().as_u16();
    let body = r.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

/// The value of one series in an exposition.
fn sample(metrics: &str, series: &str) -> f64 {
    metrics
        .lines()
        .find_map(|l| l.strip_prefix(series)?.strip_prefix(' '))
        .unwrap_or_else(|| panic!("{series} missing from\n{metrics}"))
        .parse()
        .unwrap()
}

#[tokio::test]
async fn grpc_health_and_metrics_share_one_cleartext_port() {
    let r = start(ServiceOptions::default(), None).await;
    let channel = tonic::transport::Endpoint::from_shared(format!("http://{}", r.addr))
        .unwrap()
        .connect()
        .await
        .unwrap();
    let mut grpc = tonic::client::Grpc::new(channel);
    for want in [Code::Ok, Code::OverLimit] {
        grpc.ready().await.unwrap();
        let resp: RateLimitResponse = grpc
            .unary(
                tonic::Request::new(login()),
                SHOULD_RATE_LIMIT.parse().unwrap(),
                ProstCodec::<RateLimitRequest, RateLimitResponse>::default(),
            )
            .await
            .unwrap()
            .into_inner();
        assert_eq!(resp.overall_code, i32::from(want));
    }

    assert_eq!(
        http1_get(r.addr, "/healthcheck").await,
        (200, "OK\n".into())
    );
    let (status, metrics) = http1_get(r.addr, "/metrics").await;
    assert_eq!(status, 200);
    let rls = |o: &str| {
        sample(
            &metrics,
            &format!("edgefront_decision_requests_total{{frontend=\"rls\",outcome=\"{o}\"}}"),
        )
    };
    assert_eq!(rls("ok"), 1.0);
    assert_eq!(rls("over_limit"), 1.0);
    assert_eq!(rls("refused"), 0.0);
    // The gRPC channel, the health check and this scrape.
    assert_eq!(
        sample(&metrics, "edgefront_decision_connections_total"),
        3.0
    );
    assert_eq!(
        sample(
            &metrics,
            "edgefront_decision_duration_seconds_count{frontend=\"rls\"}"
        ),
        2.0
    );
    assert_eq!(http1_get(r.addr, "/nowhere").await.0, 404);

    r.stop.send(()).unwrap();
    let report = r.done.await.unwrap();
    assert_eq!(report.forced, 0);
    assert!(r.server.draining());
}

/// A rustls client trusting the fixture CA, presenting `cert` when given,
/// offering h2.
fn client_config(cert: Option<&str>) -> Arc<ClientConfig> {
    let mut roots = RootCertStore::empty();
    for c in CertificateDer::pem_file_iter(fixture("ca.crt")).unwrap() {
        roots.add(c.unwrap()).unwrap();
    }
    let builder = ClientConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots);
    let mut cfg = match cert {
        Some(base) => {
            let chain = CertificateDer::pem_file_iter(fixture(&format!("{base}.crt")))
                .unwrap()
                .map(Result::unwrap)
                .collect();
            let key = PrivateKeyDer::from_pem_file(fixture(&format!("{base}.key"))).unwrap();
            builder.with_client_auth_cert(chain, key).unwrap()
        }
        None => builder.with_no_client_auth(),
    };
    cfg.alpn_protocols = vec![b"h2".to_vec()];
    Arc::new(cfg)
}

/// `ShouldRateLimit` over TLS and HTTP/2 presenting `cert`: the gRPC
/// status, or the error that ended the connection or the stream.
async fn tls_call(addr: SocketAddr, cert: Option<&str>) -> Result<(i32, Option<i32>), String> {
    let tcp = TcpStream::connect(addr).await.unwrap();
    let tls = tokio::time::timeout(
        Duration::from_secs(5),
        tokio_rustls::TlsConnector::from(client_config(cert))
            .connect(ServerName::try_from("default.test").unwrap(), tcp),
    )
    .await
    .unwrap()
    .map_err(|e| e.to_string())?;
    assert_eq!(tls.get_ref().1.alpn_protocol(), Some(&b"h2"[..]));
    let (mut send, conn) =
        hyper::client::conn::http2::handshake(TokioExecutor::new(), TokioIo::new(tls))
            .await
            .map_err(|e| e.to_string())?;
    tokio::spawn(conn);
    let payload = login().encode_to_vec();
    let mut framed = vec![0];
    framed.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_be_bytes());
    framed.extend_from_slice(&payload);
    let req = http::Request::post(format!("https://default.test{SHOULD_RATE_LIMIT}"))
        .header("content-type", "application/grpc")
        .header("te", "trailers")
        .body(Full::new(Bytes::from(framed)))
        .unwrap();
    let resp = send.send_request(req).await.map_err(|e| e.to_string())?;
    let (parts, body) = resp.into_parts();
    let collected = body.collect().await.map_err(|e| e.to_string())?;
    let trailers = collected.trailers().cloned().unwrap_or_default();
    let code = trailers
        .get("grpc-status")
        .or_else(|| parts.headers.get("grpc-status"))
        .unwrap()
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    let body = collected.to_bytes();
    let overall = (code == 0).then(|| RateLimitResponse::decode(&body[5..]).unwrap().overall_code);
    Ok((code, overall))
}

#[tokio::test]
async fn tls_with_client_certificates_and_a_required_name() {
    let r = start(
        ServiceOptions {
            client_san: Some("client.example.com".into()),
            ..ServiceOptions::default()
        },
        Some(TlsFiles {
            cert_file: fixture("default.crt"),
            key_file: fixture("default.key"),
            client_ca_file: Some(fixture("ca.crt")),
        }),
    )
    .await;
    // The client certificate carries client.example.com.
    assert_eq!(
        tls_call(r.addr, Some("client")).await.unwrap(),
        (0, Some(i32::from(Code::Ok)))
    );
    assert_eq!(
        tls_call(r.addr, Some("client")).await.unwrap(),
        (0, Some(i32::from(Code::OverLimit)))
    );
    // Chains to the CA but lacks the name: denied per request.
    assert_eq!(
        tls_call(r.addr, Some("client-rotated")).await.unwrap(),
        (tonic::Code::PermissionDenied as i32, None)
    );
    // From another CA, or no certificate at all: the handshake fails.
    assert!(tls_call(r.addr, Some("client-other")).await.is_err());
    assert!(tls_call(r.addr, None).await.is_err());

    let metrics = r.server.registry().render();
    let rls = |o: &str| {
        sample(
            &metrics,
            &format!("edgefront_decision_requests_total{{frontend=\"rls\",outcome=\"{o}\"}}"),
        )
    };
    assert_eq!(rls("ok"), 1.0);
    assert_eq!(rls("over_limit"), 1.0);
    assert_eq!(rls("denied"), 1.0);
    assert_eq!(
        sample(
            &metrics,
            "edgefront_decision_tls_handshakes_total{result=\"ok\"}"
        ),
        3.0
    );
    assert_eq!(
        sample(
            &metrics,
            "edgefront_decision_tls_handshakes_total{result=\"error\"}"
        ),
        2.0
    );
    assert_eq!(
        sample(
            &metrics,
            "edgefront_decision_tls_handshake_duration_seconds_count"
        ),
        5.0
    );
    assert_eq!(
        sample(&metrics, "edgefront_decision_connections_total"),
        5.0
    );
    r.stop.send(()).unwrap();
    assert_eq!(r.done.await.unwrap().forced, 0);
}
