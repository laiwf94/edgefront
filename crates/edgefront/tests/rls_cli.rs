//! `edgefront rls` end to end: the binary reads an envoyproxy/ratelimit
//! config tree from the service's environment variables and answers
//! `ShouldRateLimit` over gRPC, a tonic client in the place of Envoy, on
//! the shared decision listener with its health check and metrics, in
//! cleartext and over TLS with client certificates.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use edgefront_limiter::service::proto::envoy::extensions::common::ratelimit::v3::{
    RateLimitDescriptor, rate_limit_descriptor,
};
use edgefront_limiter::service::proto::envoy::service::ratelimit::v3::rate_limit_response::Code;
use edgefront_limiter::service::proto::envoy::service::ratelimit::v3::{
    RateLimitRequest, RateLimitResponse,
};
use edgefront_limiter::service::rls::{ProstCodec, SHOULD_RATE_LIMIT};

const EDGEFRONT: &str = env!("CARGO_BIN_EXE_edgefront");
const TIMEOUT: Duration = Duration::from_secs(10);

const CONFIG: &str = "
domain: edge
descriptors:
  - key: remote_address
    rate_limit: {unit: hour, requests_per_unit: 2}
";

/// A config tree under the default app directory, `config`.
fn tree(name: &str, yaml: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("rls-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("config")).unwrap();
    std::fs::write(root.join("config/edge.yaml"), yaml).unwrap();
    root
}

fn command(root: &PathBuf) -> Command {
    let mut cmd = Command::new(EDGEFRONT);
    cmd.args(["rls", "--listen", "127.0.0.1:0"])
        .env("RUNTIME_ROOT", root)
        .env("LIMIT_RESPONSE_HEADERS_ENABLED", "true")
        .env("EDGEFRONT_LOG", "info");
    cmd
}

/// A running `edgefront rls`, stopped with SIGTERM when dropped.
struct Proc {
    child: Child,
    addr: SocketAddr,
}

impl Proc {
    fn stop(&mut self) -> Option<i32> {
        let _ = Command::new("kill")
            .args(["-TERM", &self.child.id().to_string()])
            .status();
        let deadline = Instant::now() + TIMEOUT;
        while Instant::now() < deadline {
            if let Ok(Some(status)) = self.child.try_wait() {
                return status.code();
            }
            thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        None
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            self.stop();
        }
    }
}

fn start(root: &PathBuf) -> Proc {
    start_with(root, &[])
}

fn start_with(root: &PathBuf, env: &[(&str, String)]) -> Proc {
    start_redis(root, &[], env).0
}

/// Starts `edgefront rls` with `args` added, returning the listening line
/// too.
fn start_redis(root: &PathBuf, args: &[&str], env: &[(&str, String)]) -> (Proc, String) {
    let mut cmd = command(root);
    cmd.args(args);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("start edgefront rls");
    let stdout = child.stdout.take().unwrap();
    let (tx, lines) = mpsc::channel::<String>();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let deadline = Instant::now() + TIMEOUT;
    let line = loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match lines.recv_timeout(left) {
            Ok(line) if line.contains("\"listening\"") => break line,
            Ok(_) => {}
            Err(_) => panic!("edgefront rls did not start"),
        }
    };
    let key = "\"rls\":\"";
    let at = line.find(key).unwrap() + key.len();
    let addr = line[at..].split('"').next().unwrap().parse().unwrap();
    thread::spawn(move || while lines.recv().is_ok() {});
    (Proc { child, addr }, line)
}

/// A GET over HTTP/1.1 on a fresh connection: the whole response.
fn http_get(addr: SocketAddr, path: &str) -> String {
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(TIMEOUT)).unwrap();
    write!(
        s,
        "GET {path} HTTP/1.1\r\nHost: rls\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    out
}

fn request(client: &str) -> RateLimitRequest {
    RateLimitRequest {
        domain: "edge".into(),
        descriptors: vec![RateLimitDescriptor {
            entries: vec![rate_limit_descriptor::Entry {
                key: "remote_address".into(),
                value: client.into(),
            }],
            ..Default::default()
        }],
        hits_addend: 0,
    }
}

async fn ask(addr: SocketAddr, client: &str) -> RateLimitResponse {
    let channel = tonic::transport::Endpoint::from_shared(format!("http://{addr}"))
        .unwrap()
        .connect()
        .await
        .expect("a gRPC channel");
    let mut grpc = tonic::client::Grpc::new(channel);
    grpc.ready().await.unwrap();
    grpc.unary(
        tonic::Request::new(request(client)),
        SHOULD_RATE_LIMIT.parse().unwrap(),
        ProstCodec::<RateLimitRequest, RateLimitResponse>::default(),
    )
    .await
    .expect("an answer")
    .into_inner()
}

// Multi-threaded, so the clients' connections answer the server's GOAWAY
// while the test thread waits for the process to exit.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn answers_from_the_config_tree_and_stops_on_sigterm() {
    let root = tree("serve", CONFIG);
    let mut rls = start(&root);
    let codes: Vec<i32> = {
        let mut out = Vec::new();
        for _ in 0..3 {
            out.push(ask(rls.addr, "10.0.0.1").await.overall_code);
        }
        out
    };
    assert_eq!(
        codes,
        [Code::Ok as i32, Code::Ok as i32, Code::OverLimit as i32]
    );
    // Another client has its own counter, and the answer carries the
    // RateLimit-* headers LIMIT_RESPONSE_HEADERS_ENABLED asks for.
    let other = ask(rls.addr, "10.0.0.2").await;
    assert_eq!(other.overall_code, Code::Ok as i32);
    let names: Vec<&str> = other
        .response_headers_to_add
        .iter()
        .map(|h| h.key.as_str())
        .collect();
    assert_eq!(
        names,
        ["RateLimit-Limit", "RateLimit-Remaining", "RateLimit-Reset"]
    );
    // The health check and the metrics share the port.
    let health = http_get(rls.addr, "/healthcheck");
    assert!(health.starts_with("HTTP/1.1 200"), "{health}");
    assert!(health.ends_with("\r\n\r\nOK\n"), "{health}");
    let metrics = http_get(rls.addr, "/metrics");
    assert!(metrics.starts_with("HTTP/1.1 200"), "{metrics}");
    for series in [
        "edgefront_decision_requests_total{frontend=\"rls\",outcome=\"ok\"} 3",
        "edgefront_decision_requests_total{frontend=\"rls\",outcome=\"over_limit\"} 1",
        "edgefront_decision_requests_total{frontend=\"rls\",outcome=\"refused\"} 0",
        "edgefront_decision_duration_seconds_count{frontend=\"rls\"} 4",
        "edgefront_decision_in_flight 0",
    ] {
        assert!(metrics.contains(series), "{series} missing from\n{metrics}");
    }
    assert_eq!(rls.stop(), Some(0));
    let _ = std::fs::remove_dir_all(root);
}

/// A JSON POST over HTTP/1.1 on a fresh connection: the status line and
/// the body.
fn http_post(addr: SocketAddr, path: &str, body: &str) -> (String, String) {
    let mut s = std::net::TcpStream::connect(addr).unwrap();
    s.set_read_timeout(Some(TIMEOUT)).unwrap();
    write!(
        s,
        "POST {path} HTTP/1.1\r\nHost: rls\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut out = String::new();
    s.read_to_string(&mut out).unwrap();
    let (head, body) = out.split_once("\r\n\r\n").unwrap();
    (head.lines().next().unwrap().to_owned(), body.to_owned())
}

fn json_for(client: &str) -> String {
    format!(
        r#"{{"domain":"edge","descriptors":[{{"entries":[{{"key":"remote_address","value":"{client}"}}]}}]}}"#
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_json_api_decides_beside_grpc_on_the_same_counters() {
    let root = tree("json", CONFIG);
    let mut rls = start(&root);
    let (status, body) = http_post(rls.addr, "/v1/decide", &json_for("10.1.0.1"));
    assert_eq!(status, "HTTP/1.1 200 OK");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(v["allow"], true, "{body}");
    assert_eq!(v["remaining"], 1);
    assert_eq!(v["retry_after"], 0);
    // gRPC takes the last one of the same counter.
    assert_eq!(
        ask(rls.addr, "10.1.0.1").await.overall_code,
        Code::Ok as i32
    );
    let batch = format!(
        r#"{{"requests":[{},{}]}}"#,
        json_for("10.1.0.1"),
        json_for("10.1.0.2")
    );
    let (status, body) = http_post(rls.addr, "/v1/decide/batch", &batch);
    assert_eq!(status, "HTTP/1.1 200 OK");
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    let results = v["results"].as_array().unwrap();
    assert_eq!(results[0]["allow"], false, "{body}");
    let retry = results[0]["retry_after"].as_u64().unwrap();
    assert!((1..=3600).contains(&retry), "{body}");
    assert_eq!(results[1]["allow"], true);
    let (status, body) = http_post(rls.addr, "/v1/decide", "{}");
    assert_eq!(status, "HTTP/1.1 400 Bad Request");
    assert!(body.contains("missing field"), "{body}");

    let metrics = http_get(rls.addr, "/metrics");
    for series in [
        "edgefront_decision_requests_total{frontend=\"http\",outcome=\"ok\"} 1",
        "edgefront_decision_requests_total{frontend=\"http\",outcome=\"over_limit\"} 1",
        "edgefront_decision_requests_total{frontend=\"http\",outcome=\"invalid\"} 1",
        "edgefront_decision_requests_total{frontend=\"rls\",outcome=\"ok\"} 1",
    ] {
        assert!(metrics.contains(series), "{series} missing from\n{metrics}");
    }
    assert_eq!(rls.stop(), Some(0));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_config_the_service_refuses_exits_2() {
    let root = tree(
        "bad",
        "domain: edge\ndescriptors:\n  - key: a\n    nonsense: 1\n",
    );
    let out = command(&root).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("config/edge.yaml"), "{err}");
    let _ = std::fs::remove_dir_all(root);
}

/// Sends `request` on `s` and reads exactly `answer.len()` bytes back.
fn resp_ask(s: &mut std::net::TcpStream, request: &[u8], answer: &[u8]) {
    s.write_all(request).unwrap();
    let mut got = vec![0; answer.len()];
    s.read_exact(&mut got).unwrap();
    assert_eq!(
        String::from_utf8_lossy(&got),
        String::from_utf8_lossy(answer)
    );
}

#[test]
fn serves_the_redis_front_end_beside_the_decision_service() {
    let root = tree("redis", "domain: edge\ndescriptors: []\n");
    let (mut rls, line) = start_redis(
        &root,
        &["--redis", "127.0.0.1:0", "--redis-max-memory", "1048576"],
        &[("REDIS_PASSWORD", "pw".to_owned())],
    );
    let key = "\"redis\":\"";
    let at = line.find(key).expect("the listening line names redis") + key.len();
    let redis: SocketAddr = line[at..].split('"').next().unwrap().parse().unwrap();
    assert_ne!(redis, rls.addr);
    let mut s = std::net::TcpStream::connect(redis).unwrap();
    s.set_read_timeout(Some(TIMEOUT)).unwrap();
    resp_ask(&mut s, b"PING\r\n", b"-NOAUTH Authentication required.\r\n");
    // A pipeline: AUTH, then redis-cell's answer to a first CL.THROTTLE
    // and an INCR window.
    resp_ask(
        &mut s,
        b"AUTH pw\r\n*5\r\n$11\r\nCL.THROTTLE\r\n$1\r\nk\r\n$1\r\n4\r\n$1\r\n1\r\n$2\r\n60\r\n\
          INCR w\r\nEXPIRE w 60 NX\r\nINCR w\r\n",
        b"+OK\r\n*5\r\n:0\r\n:5\r\n:4\r\n:-1\r\n:60\r\n:1\r\n:1\r\n:2\r\n",
    );
    // The decision service still answers on its own port.
    assert!(http_get(rls.addr, "/healthcheck").starts_with("HTTP/1.1 200"));
    // SIGTERM stops both listeners and closes the Redis connection.
    assert_eq!(rls.stop(), Some(0));
    let mut rest = Vec::new();
    assert_eq!(s.read_to_end(&mut rest).unwrap(), 0);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_redis_address_in_use_exits_1() {
    let root = tree("redis-busy", "domain: edge\ndescriptors: []\n");
    let taken = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = taken.local_addr().unwrap().to_string();
    let out = command(&root).args(["--redis", &addr]).output().unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stdout).contains("cannot listen"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn bad_usage_exits_2() {
    let out = Command::new(EDGEFRONT)
        .args(["rls", "--listen"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("usage: edgefront rls"));
}

fn fixture(name: &str) -> String {
    format!(
        "{}/../edgefront-core/tests/fixtures/tls/{name}",
        env!("CARGO_MANIFEST_DIR")
    )
}

/// `ShouldRateLimit` over TLS and HTTP/2, presenting the fixture client
/// certificate `cert`: the gRPC status and, when OK, the overall code.
async fn ask_tls(addr: SocketAddr, cert: &str) -> Result<(i32, Option<i32>), String> {
    use http_body_util::{BodyExt, Full};
    use hyper_util::rt::{TokioExecutor, TokioIo};
    use prost::Message;
    use rustls::pki_types::pem::PemObject;
    use rustls::pki_types::{CertificateDer, PrivateKeyDer, ServerName};

    let mut roots = rustls::RootCertStore::empty();
    for c in CertificateDer::pem_file_iter(fixture("ca.crt")).unwrap() {
        roots.add(c.unwrap()).unwrap();
    }
    let chain = CertificateDer::pem_file_iter(fixture(&format!("{cert}.crt")))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let key = PrivateKeyDer::from_pem_file(fixture(&format!("{cert}.key"))).unwrap();
    let mut cfg = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_root_certificates(roots)
    .with_client_auth_cert(chain, key)
    .unwrap();
    cfg.alpn_protocols = vec![b"h2".to_vec()];
    let tcp = tokio::net::TcpStream::connect(addr).await.unwrap();
    let tls = tokio_rustls::TlsConnector::from(Arc::new(cfg))
        .connect(ServerName::try_from("default.test").unwrap(), tcp)
        .await
        .map_err(|e| e.to_string())?;
    let (mut send, conn) =
        hyper::client::conn::http2::handshake(TokioExecutor::new(), TokioIo::new(tls))
            .await
            .map_err(|e| e.to_string())?;
    tokio::spawn(conn);
    let payload = request("10.0.0.9").encode_to_vec();
    let mut framed = vec![0];
    framed.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_be_bytes());
    framed.extend_from_slice(&payload);
    let req = http::Request::post(format!("https://default.test{SHOULD_RATE_LIMIT}"))
        .header("content-type", "application/grpc")
        .header("te", "trailers")
        .body(Full::new(bytes::Bytes::from(framed)))
        .unwrap();
    let resp = send.send_request(req).await.map_err(|e| e.to_string())?;
    let (parts, body) = resp.into_parts();
    let collected = body.collect().await.map_err(|e| e.to_string())?;
    let trailers = collected.trailers().cloned().unwrap_or_default();
    let code: i32 = trailers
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

fn tls_env() -> Vec<(&'static str, String)> {
    vec![
        ("GRPC_SERVER_USE_TLS", "true".to_owned()),
        ("GRPC_SERVER_TLS_CERT", fixture("default.crt")),
        ("GRPC_SERVER_TLS_KEY", fixture("default.key")),
        ("GRPC_CLIENT_TLS_CACERT", fixture("ca.crt")),
        ("GRPC_CLIENT_TLS_SAN", "client.example.com".to_owned()),
    ]
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn serves_tls_with_client_certificates_from_the_services_variables() {
    let root = tree("tls", CONFIG);
    let mut rls = start_with(&root, &tls_env());
    let ok = Some(Code::Ok as i32);
    assert_eq!(ask_tls(rls.addr, "client").await, Ok((0, ok)));
    assert_eq!(ask_tls(rls.addr, "client").await, Ok((0, ok)));
    assert_eq!(
        ask_tls(rls.addr, "client").await,
        Ok((0, Some(Code::OverLimit as i32)))
    );
    // Signed by the CA, without the name GRPC_CLIENT_TLS_SAN requires.
    assert_eq!(
        ask_tls(rls.addr, "client-rotated").await,
        Ok((tonic::Code::PermissionDenied as i32, None))
    );
    // Signed by another CA.
    assert!(ask_tls(rls.addr, "client-other").await.is_err());
    assert_eq!(rls.stop(), Some(0));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn tls_files_that_cannot_be_loaded_exit_2() {
    let root = tree("tls-bad", CONFIG);
    let mut env = tls_env();
    env[1].1 = fixture("absent.crt");
    let mut cmd = command(&root);
    for (k, v) in &env {
        cmd.env(k, v);
    }
    let out = cmd.output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("absent.crt"), "{err}");
    let _ = std::fs::remove_dir_all(root);
}
