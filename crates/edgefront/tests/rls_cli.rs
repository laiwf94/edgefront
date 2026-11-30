//! `edgefront rls` end to end: the binary reads an envoyproxy/ratelimit
//! config tree from the service's environment variables and answers
//! `ShouldRateLimit` over gRPC, a tonic client in the place of Envoy.

use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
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
    let mut child = command(root)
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
    Proc { child, addr }
}

async fn ask(addr: SocketAddr, client: &str) -> RateLimitResponse {
    let channel = tonic::transport::Endpoint::from_shared(format!("http://{addr}"))
        .unwrap()
        .connect()
        .await
        .expect("a gRPC channel");
    let mut grpc = tonic::client::Grpc::new(channel);
    grpc.ready().await.unwrap();
    let req = RateLimitRequest {
        domain: "edge".into(),
        descriptors: vec![RateLimitDescriptor {
            entries: vec![rate_limit_descriptor::Entry {
                key: "remote_address".into(),
                value: client.into(),
            }],
            ..Default::default()
        }],
        hits_addend: 0,
    };
    grpc.unary(
        tonic::Request::new(req),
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

#[test]
fn bad_usage_exits_2() {
    let out = Command::new(EDGEFRONT)
        .args(["rls", "--listen"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("usage: edgefront rls"));
}
