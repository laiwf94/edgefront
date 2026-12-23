use super::*;

use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

fn scenario() -> Scenario {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("scenarios/resp.toml");
    Scenario::parse(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn work(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "edgefront-bench-resp-test-{}-{name}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

const CSV: &str = "\"test\",\"rps\",\"avg_latency_ms\",\"min_latency_ms\",\"p50_latency_ms\",\"p95_latency_ms\",\"p99_latency_ms\",\"max_latency_ms\"\n\"INCR w:__rand_int__\",\"975609.75\",\"0.756\",\"0.176\",\"0.743\",\"1.159\",\"1.431\",\"2.087\"\n";

#[test]
fn the_scenario_parses() {
    let s = scenario();
    assert_eq!(s.name, "resp");
    assert!(s.pipeline > 1, "the scenario is pipelined");
    let names: Vec<&str> = s.commands.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["CL.THROTTLE", "INCR"]);
    assert!(s.commands[0].cell);
    assert!(!s.commands[1].cell);
}

#[test]
fn mistakes_are_refused() {
    let base =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("scenarios/resp.toml"))
            .unwrap();
    for (from, to) in [
        ("requests = ", "requests = 0 #"),
        ("pipeline = ", "pipeline = 0 #"),
        ("runs = ", "runs = 0 #"),
        ("name = \"INCR\"", "name = \"CL.THROTTLE\""),
        ("\"w:__rand_int__\"", "\"w\""),
        ("args = [\"INCR\"", "args = [\"\", \"INCR\""),
        ("name = \"resp\"", "name = \"resp\"\nunknown = 1"),
    ] {
        assert!(base.contains(from), "{from}");
        let text = base.replacen(from, to, 1);
        assert!(Scenario::parse(&text).is_err(), "{to} was taken");
    }
    let mut s = scenario();
    s.commands.clear();
    assert!(s.check().is_err());
    s = scenario();
    s.commands[0].args.clear();
    assert!(s.check().is_err());
}

#[test]
fn benchmark_args_carry_the_scenario() {
    let s = scenario();
    let a = s.benchmark_args(&s.commands[1], "127.0.0.1:7000".parse().unwrap(), 42);
    let want: Vec<String> = [
        "-h",
        "127.0.0.1",
        "-p",
        "7000",
        "-n",
        "42",
        "-c",
        &s.clients.to_string(),
        "-P",
        &s.pipeline.to_string(),
        "-r",
        &s.keys.to_string(),
        "--threads",
        &s.threads.to_string(),
        "--csv",
        "INCR",
        "w:__rand_int__",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    assert_eq!(a, want);
}

#[test]
fn rounds_rotate_the_targets() {
    let s = scenario();
    let t = [
        Target::Edgefront("e".into()),
        Target::Redis {
            server: "r".into(),
            cell: None,
        },
    ];
    assert_eq!(s.round(&t, 0), [&t[0], &t[1]]);
    assert_eq!(s.round(&t, 1), [&t[1], &t[0]]);
    assert_eq!(s.round(&t, 2), [&t[0], &t[1]]);
}

#[test]
fn targets_answer_cell_commands_only_with_the_module() {
    let s = scenario();
    let cell = &s.commands[0];
    let incr = &s.commands[1];
    let e = Target::Edgefront("e".into());
    let r = Target::Redis {
        server: "r".into(),
        cell: None,
    };
    let rc = Target::Redis {
        server: "r".into(),
        cell: Some("m.so".into()),
    };
    assert!(e.answers(cell) && e.answers(incr));
    assert!(!r.answers(cell) && r.answers(incr));
    assert!(rc.answers(cell) && rc.answers(incr));
    assert_eq!(
        [e.name(), r.name(), rc.name()],
        ["edgefront", "Redis", "Redis + redis-cell"]
    );
}

#[test]
fn csv_is_read_by_column_name() {
    let f = parse_csv(&format!("progress\r\n{CSV}")).unwrap();
    assert_eq!(
        f,
        Figures {
            rps: 975_609.75,
            avg_ms: 0.756,
            p50_ms: 0.743,
            p95_ms: 1.159,
            p99_ms: 1.431,
            max_ms: 2.087,
        }
    );
    // A command line with a comma in it: the figures are the last columns.
    let comma = CSV.replace("\"INCR w:__rand_int__\"", "\"SET a,b 1\"");
    assert_eq!(parse_csv(&comma).unwrap(), f);
    assert!(parse_csv("").unwrap_err().contains("no CSV header"));
    let header = CSV.lines().next().unwrap();
    assert!(parse_csv(header).unwrap_err().contains("no CSV row"));
    assert!(
        parse_csv(&format!("{header}\n\"x\",\"1\""))
            .unwrap_err()
            .contains("short")
    );
    let zero = CSV.replace("975609.75", "0.00");
    assert!(parse_csv(&zero).unwrap_err().contains("no requests"));
    let bad = CSV.replace("1.431", "n/a");
    assert!(parse_csv(&bad).unwrap_err().contains("p99_latency_ms"));
    let renamed = CSV.replace("p99_latency_ms", "p999_latency_ms");
    assert!(
        parse_csv(&renamed)
            .unwrap_err()
            .contains("no p99_latency_ms column")
    );
}

#[test]
fn requests_are_multibulk() {
    assert_eq!(
        encode(&["INCR".into(), "k".into()]),
        b"*2\r\n$4\r\nINCR\r\n$1\r\nk\r\n"
    );
}

#[test]
fn the_listening_line_names_the_redis_front_end() {
    let line = r#"{"timestamp":"t","level":"INFO","fields":{"message":"listening","rls":"127.0.0.1:1","redis":"127.0.0.1:4242","tls":false},"target":"edgefront::rls"}"#;
    assert_eq!(listening(line), Some("127.0.0.1:4242".parse().unwrap()));
    assert_eq!(listening(&line.replace("\"listening\"", "\"other\"")), None);
    assert_eq!(listening(&line.replace("\"redis\"", "\"other\"")), None);
    assert_eq!(listening("not json"), None);
}

/// A RESP server on loopback that answers every command `:1`, or an
/// error when the command is `BAD`; it stops when `stop` is set.
fn fake_server(stop: Arc<AtomicBool>) -> SocketAddr {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = l.local_addr().unwrap();
    l.set_nonblocking(true).unwrap();
    std::thread::spawn(move || {
        while !stop.load(Ordering::Relaxed) {
            let Ok((mut s, _)) = l.accept() else {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            };
            s.set_nonblocking(false).unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap_or(0);
            let answer: &[u8] = if buf[..n].windows(3).any(|w| w == b"BAD") {
                b"-ERR no\r\n"
            } else {
                b":1\r\n"
            };
            let _ = s.write_all(answer);
        }
    });
    addr
}

#[test]
fn a_run_loads_each_target_and_summarizes_the_rounds() {
    let dir = work("run");
    let stop = Arc::new(AtomicBool::new(false));
    let addr = fake_server(stop.clone());
    let edgefront = script(
        &dir,
        "edgefront",
        &format!(
            "echo '{{\"fields\":{{\"message\":\"config\"}}}}'\n\
             echo '{{\"fields\":{{\"message\":\"listening\",\"rls\":\"127.0.0.1:1\",\"redis\":\"{addr}\"}}}}'\n\
             exec sleep 30"
        ),
    );
    let calls = dir.join("calls");
    let bench = script(
        &dir,
        "redis-benchmark",
        &format!("echo \"$@\" >> {}\nprintf '%s' '{}'", calls.display(), CSV),
    );
    let mut s = scenario();
    s.runs = 3;
    s.warmup_requests = 7;
    s.server_cpus = None;
    s.client_cpus = None;
    let targets = [Target::Edgefront(edgefront)];
    let mut seen = 0;
    let report = run(&s, &targets, &bench, |_| seen += 1).unwrap();
    assert_eq!(seen, 6);
    assert_eq!(report.points.len(), 6);
    assert!(report.points.iter().all(|p| p.figures.is_some()));
    // A warm-up and a measured run of each command each round.
    let calls = std::fs::read_to_string(&calls).unwrap();
    assert_eq!(calls.lines().count(), 12);
    assert_eq!(calls.lines().filter(|l| l.contains("-n 7 ")).count(), 6);
    assert!(
        calls
            .lines()
            .all(|l| l.contains(&format!("-p {}", addr.port())))
    );
    assert_eq!(report.summary.len(), 2);
    let sum = &report.summary[1];
    assert_eq!(
        (sum.target.as_str(), sum.command.as_str()),
        ("edgefront", "INCR")
    );
    assert_eq!(sum.runs, 3);
    assert_eq!(sum.rps, 975_609.75);
    assert_eq!(sum.p99_ms, 1.431);
    let md = report.markdown();
    assert!(
        md.contains("| edgefront | INCR | 3 | 975610 | 0.743 | 1.431 | 2.087 |"),
        "{md}"
    );
    assert!(
        md.contains("| 3 | edgefront | CL.THROTTLE | 975610 |"),
        "{md}"
    );

    // An error answer to the check before a run fails it.
    s.commands[1].args = vec!["BAD".into(), "x:__rand_int__".into()];
    let err = run(&s, &targets, &bench, |_| {}).unwrap_err();
    assert!(err.contains("INCR: -ERR no"), "{err}");
    // So does redis-benchmark failing.
    s = scenario();
    s.server_cpus = None;
    s.client_cpus = None;
    let failing = script(&dir, "failing", "echo nope >&2\nexit 3");
    let err = run(&s, &targets, &failing, |_| {}).unwrap_err();
    assert!(err.contains("nope"), "{err}");
    stop.store(true, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_redis_target_without_the_module_skips_cell_commands() {
    let s = scenario();
    let points = vec![
        Point {
            target: "Redis".into(),
            command: "CL.THROTTLE".into(),
            round: 0,
            figures: None,
            per_cpu_second: None,
            peak_rss_kib: None,
        },
        Point {
            target: "Redis".into(),
            command: "INCR".into(),
            round: 0,
            figures: Some(parse_csv(CSV).unwrap()),
            per_cpu_second: Some(1e6),
            peak_rss_kib: Some(2048),
        },
    ];
    let targets = [Target::Redis {
        server: "r".into(),
        cell: None,
    }];
    let summary = summarize(&s, &targets, &points);
    assert_eq!(summary.len(), 1);
    assert_eq!(summary[0].command, "INCR");
    assert_eq!(summary[0].per_cpu_second, Some(1e6));
    assert_eq!(summary[0].peak_rss_kib, Some(2048));
    let report = Report {
        scenario: s.name.clone(),
        clients: s.clients,
        pipeline: s.pipeline,
        threads: s.threads,
        requests: s.requests,
        summary,
        points,
    };
    let md = report.markdown();
    assert!(
        md.contains("| 1 | Redis | CL.THROTTLE | not answered |"),
        "{md}"
    );
    assert!(md.contains("| 1000000 | 2.0 |"), "{md}");
}

#[test]
fn servers_that_cannot_start_fail_the_run() {
    let dir = work("start");
    let s = scenario();
    let bench = Path::new("/nonexistent/redis-benchmark");
    let missing = [Target::Edgefront("/nonexistent/edgefront".into())];
    let err = run(&s, &missing, bench, |_| {}).unwrap_err();
    assert!(err.contains("/nonexistent/edgefront"), "{err}");
    let silent = script(&dir, "silent", "exit 0");
    let err = run(&s, &[Target::Edgefront(silent)], bench, |_| {}).unwrap_err();
    assert!(err.contains("did not start listening"), "{err}");
    let exits = script(&dir, "redis-server", "exit 1");
    let redis = [Target::Redis {
        server: exits,
        cell: Some("cell.so".into()),
    }];
    let err = run(&s, &redis, bench, |_| {}).unwrap_err();
    assert!(err.contains("exited"), "{err}");
    let missing_redis = [Target::Redis {
        server: "/nonexistent/redis-server".into(),
        cell: None,
    }];
    assert!(run(&s, &missing_redis, bench, |_| {}).is_err());
    assert!(
        run(&s, &[], bench, |_| {})
            .unwrap_err()
            .contains("no target")
    );
    let _ = std::fs::remove_dir_all(&dir);
}
