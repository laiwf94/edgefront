//! The decision service scenario (`scenarios/rls.toml`) end to end through
//! the load generator's side of a run, against edgefront's rate limit
//! service in process, on the config file the benchmark's targets load:
//! closed-loop streams of `ShouldRateLimit` calls, every one decided.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use edgefront_bench::origin::Origin;
use edgefront_bench::report::{BenchResult, ScenarioInfo};
use edgefront_bench::scenario::{Load, RequestKind, Scenario};
use edgefront_bench::targets::{LoadOptions, Target, load_and_measure};
use edgefront_core::config::Http2;
use edgefront_core::h2::Settings;
use edgefront_core::listener::{Handler, ServerLimits, serve};
use edgefront_limiter::descriptor::{DescriptorConfig, DescriptorLimiter};
use edgefront_limiter::service::proto::envoy::service::ratelimit::v3::rate_limit_response::Code;
use edgefront_limiter::service::rls::RateLimitService;
use hyper::body::Incoming;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn scenario_file() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scenarios/rls.toml")
}

/// The YAML without its leading comment.
fn config_body(dir: &Path) -> String {
    let text = std::fs::read_to_string(dir.join("ratelimit.yaml")).unwrap();
    text.lines()
        .skip_while(|l| l.starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The service, counting the calls it answers and the clients it sees.
struct Counting {
    service: RateLimitService,
    calls: AtomicU64,
}

impl Handler for Counting {
    type Body = edgefront_limiter::service::Body;

    async fn call(
        self: Arc<Self>,
        req: http::Request<Incoming>,
        _: SocketAddr,
    ) -> http::Response<edgefront_limiter::service::Body> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        self.service.call(req.map(tonic::body::Body::new)).await
    }
}

/// edgefront's service on the targets' config, on a runtime and threads of
/// its own so the load generator never waits on its scheduler.
fn service() -> (SocketAddr, Arc<Counting>) {
    let yaml =
        std::fs::read_to_string(repo().join("bench/targets/edgefront-rls/ratelimit.yaml")).unwrap();
    let cfg = DescriptorConfig::load(&[("bench.yaml", yaml.as_str())], false).unwrap();
    let counting = Arc::new(Counting {
        service: RateLimitService::new(Arc::new(DescriptorLimiter::new(cfg, 1 << 20))),
        calls: AtomicU64::new(0),
    });
    let (tx, rx) = std::sync::mpsc::channel();
    let handler = Arc::clone(&counting);
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            tx.send(socket.local_addr().unwrap()).unwrap();
            let limits = ServerLimits {
                http2: Some(Settings::from(&Http2 {
                    cleartext: true,
                    ..Http2::default()
                })),
                ..ServerLimits::default()
            };
            serve(socket, handler, limits, std::future::pending()).await;
        });
    });
    (rx.recv().unwrap(), counting)
}

#[test]
fn the_scenario_is_closed_loop_decision_calls() {
    let s = Scenario::load(scenario_file()).unwrap();
    assert_eq!(s.kind, RequestKind::Rls);
    assert_eq!(s.streams(), Some(64));
    assert_eq!(s.connections, 4);
    let call = s.rls.as_ref().unwrap();
    assert_eq!(
        (call.domain.as_str(), call.key.as_str()),
        ("bench", "remote_address")
    );
    assert_eq!(s.keys.count, 100_000);
    assert_eq!(s.working_set(), 0);
    let info = ScenarioInfo::of(&s);
    assert_eq!(info.requests.as_deref(), Some("rls"));
    assert_eq!(info.streams, Some(64));
    assert_eq!((info.warmup_secs, info.measured_secs), (5.0, 30.0));
}

#[test]
fn both_targets_load_the_same_limits() {
    let edgefront = Target::load(&repo().join("bench/targets/edgefront-rls")).unwrap();
    let upstream = Target::load(&repo().join("bench/targets/ratelimit-redis")).unwrap();
    for t in [&edgefront, &upstream] {
        assert_eq!(
            (t.kind.as_str(), t.track.as_str(), t.port),
            ("service", "limiter", 8081)
        );
    }
    assert_eq!(edgefront.container.command, ["rls"]);
    assert_eq!(upstream.sidecars.len(), 1);
    assert_eq!(upstream.sidecars[0].name, "redis");
    assert_eq!(
        config_body(&edgefront.dir),
        config_body(&upstream.dir),
        "the two targets must decide on the same limits"
    );
    // edgefront reads its file from the same place by the same variables
    // as the upstream service.
    for var in [
        "GRPC_PORT",
        "RUNTIME_ROOT",
        "RUNTIME_SUBDIRECTORY",
        "RUNTIME_APPDIRECTORY",
        "RUNTIME_IGNOREDOTFILES",
    ] {
        assert_eq!(
            edgefront.container.env.get(var),
            upstream.container.env.get(var),
            "{var}"
        );
    }
    assert_eq!(edgefront.container.files, upstream.container.files);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_call_is_decided_at_the_scenarios_concurrency() {
    let mut s = Scenario::load(scenario_file()).unwrap();
    s.warmup = Some((0.0, Duration::from_millis(300)));
    s.load = Load::Closed {
        streams: 64,
        duration: Duration::from_secs(1),
    };
    let (addr, counting) = service();
    let origin = Origin::bind("127.0.0.1:0".parse().unwrap()).await.unwrap();
    let options = LoadOptions {
        target: addr.to_string(),
        origin: origin.addr().to_string(),
        cgroup_root: PathBuf::from("/nonexistent"),
        cgroups: vec![],
        ready_within: Duration::from_secs(5),
    };
    let outcome = load_and_measure(&s, &options).await.unwrap();
    let m = &outcome.measured;
    assert!(m.completed > 64, "{}", m.completed);
    assert_eq!(m.completed, m.scheduled);
    assert_eq!(
        m.errors.connect + m.errors.timeout + m.errors.other + m.errors.grpc,
        0,
        "{:?}",
        m.errors
    );
    assert_eq!(m.status_classes[1], m.completed, "every answer is HTTP 200");
    // No more than the streams were ever on the wire, and the decisions
    // never reached the origin.
    assert!(m.peak_in_flight <= 64, "{}", m.peak_in_flight);
    assert_eq!(m.hit_ratio, 1.0);
    // The service answered the probe, the warm-up and every measured call.
    let warmup: u64 = outcome
        .phases
        .iter()
        .filter(|p| p.warmup)
        .map(|p| p.completed)
        .sum();
    assert_eq!(
        counting.calls.load(Ordering::Relaxed),
        1 + warmup + m.completed
    );
    // The targets' limit applies to every client, and a call is decided
    // OK under it. (Its windows are a second long, so how much of one is
    // left depends on when this runs; the calls answered are counted
    // above.)
    let decided = counting
        .service
        .decide(&edgefront_bench::rls::message(
            "bench",
            "remote_address",
            "k1",
        ))
        .unwrap();
    assert_eq!(decided.overall_code, Code::Ok as i32);
    let status = &decided.statuses[0];
    let limit = status.current_limit.as_ref().unwrap();
    assert_eq!(limit.requests_per_unit, 1_000_000_000);
}

#[test]
fn a_decision_result_renders_as_decisions() {
    let s = Scenario::load(scenario_file()).unwrap();
    // A committed gRPC result, made a decision service's.
    let text = std::fs::read_to_string(
        repo().join("docs/benchmarks/data/h2-grpc/grpc-1000-streams/envoy-h2.json"),
    )
    .unwrap();
    let mut result: serde_json::Value = serde_json::from_str(&text).unwrap();
    result["track"] = "limiter".into();
    result["scenario"] = serde_json::to_value(ScenarioInfo::of(&s)).unwrap();
    result["target"]["name"] = "ratelimit-redis".into();
    result["target"]["kind"] = "service".into();
    let problems = edgefront_bench::report::validate(&result);
    assert!(problems.is_empty(), "{problems:?}");
    let result: BenchResult = serde_json::from_value(result).unwrap();
    let report = edgefront_bench::report::render("Decisions", "", &[result]);
    assert!(
        report.contains("Load: 64 concurrent streams (closed loop) over 4 HTTP/2 connections"),
        "{report}"
    );
    assert!(
        report.contains("throughput is decisions per second"),
        "{report}"
    );
    assert!(report.contains("| n/a |"), "{report}");
    assert!(
        report.contains("A closed-loop scenario has no schedule"),
        "{report}"
    );
    assert!(!report.contains("Hit ratio target"), "{report}");
}
