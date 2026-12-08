//! `edgefront-bench mirroring` on this binary, short: every mode reaches
//! the primary, the mirrored ones send the shadow their share of copies,
//! up to what the mirror's connections to the slow shadow carry, and the
//! baseline sends it none. The numbers themselves are in
//! docs/benchmarks/mirroring.md, from a release build; a debug build under
//! test load cannot resolve a 2% change in p99.

use std::path::{Path, PathBuf};

use edgefront_bench::mirroring::{Mode, Scenario, run};

const EDGEFRONT: &str = env!("CARGO_BIN_EXE_edgefront");

/// A directory of this test's own: the command line removes its default
/// work directory when it ends.
fn dir(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("bench-mirroring-{name}-{}", std::process::id()))
}

fn scenario() -> Scenario {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../edgefront-bench/scenarios/mirroring.toml"
    ))
    .unwrap();
    let mut s = Scenario::parse(&text).unwrap();
    s.rate = 400.0;
    s.connections = 8;
    s.warmup_s = 0.5;
    s.duration_s = 2.0;
    s.runs = 2;
    s.shadow_delay_ms = 600;
    s.mirror_timeout_ms = 150;
    s
}

#[test]
fn every_mode_serves_the_primary_and_mirrors_its_share() {
    let s = scenario();
    let work = dir("e2e");
    let mut seen = 0;
    let report = run(&s, Path::new(EDGEFRONT), &work, |_| seen += 1).unwrap();
    let _ = std::fs::remove_dir_all(&work);
    assert_eq!(seen, s.runs * s.modes.len());
    assert_eq!(report.points.len(), seen);
    assert_eq!(report.summary.len(), s.modes.len());
    for p in &report.points {
        assert_eq!(p.scheduled, 800, "{p:?}");
        assert_eq!(p.failed, 0, "{p:?}");
        assert_eq!(p.completed, p.scheduled, "{p:?}");
        // A primary that waited on its copy would take the mirror's full
        // 150 ms timeout.
        assert!(p.p99_us > 0.0 && p.p99_us < 100_000.0, "{p:?}");
        let mode: &Mode = s.modes.iter().find(|m| m.name == p.mode).unwrap();
        let sampled = mode.sample_per_million.unwrap_or(0) as f64 / 1e6;
        // The mirror's own connections to the shadow (128 by default) each
        // carry one copy until the shadow answers, past the timeout, so at
        // most 128 copies every 600 ms reach it: 0.53 a request at 400 a
        // second. The 10% mode stays under that and gets its whole share.
        let carried = 128.0 / (s.shadow_delay_ms as f64 / 1000.0) / s.rate;
        let want = sampled.min(carried);
        // 800 requests: five sigma of a binomial at 10% is 0.053. A copy
        // holds its connection a little longer than the shadow's delay,
        // so the bound by connections may fall a little short of 0.53.
        assert!(
            p.copies_per_request <= want + 0.06 && p.copies_per_request >= want * 0.85 - 0.06,
            "{p:?} against {want}"
        );
        if cfg!(target_os = "linux") {
            assert!(p.cpu_us_per_request.is_some(), "{p:?}");
            assert!(p.peak_rss_kib.unwrap() > 0, "{p:?}");
        }
    }
    // Each round runs every mode, starting one further along.
    assert_eq!(report.points[0].mode, s.modes[0].name);
    assert_eq!(report.points[s.modes.len()].mode, s.modes[1].name);
    let md = report.markdown();
    assert!(md.contains("| slow shadow, 100% |"), "{md}");
}

#[test]
fn the_command_line_runs_it_and_writes_json() {
    let mut s = scenario();
    s.runs = 1;
    s.modes.truncate(2);
    s.duration_s = 1.0;
    let dir = dir("cli");
    std::fs::create_dir_all(&dir).unwrap();
    let toml_path = dir.join("scenario.toml");
    let modes: String = s
        .modes
        .iter()
        .map(|m| match m.sample_per_million {
            Some(n) => format!(
                "[[modes]]\nname = \"{}\"\nsample_per_million = {n}\n",
                m.name
            ),
            None => format!("[[modes]]\nname = \"{}\"\n", m.name),
        })
        .collect();
    std::fs::write(
        &toml_path,
        format!(
            "name = \"cli\"\nrate = {}\nconnections = {}\nwarmup_s = {}\nduration_s = {}\nruns = 1\nobject_bytes = 1024\nshadow_delay_ms = {}\nmirror_timeout_ms = {}\nmax_in_flight = 64\n{modes}",
            s.rate, s.connections, s.warmup_s, s.duration_s, s.shadow_delay_ms, s.mirror_timeout_ms
        ),
    )
    .unwrap();
    let json = dir.join("out.json");
    let args: Vec<String> = [
        "mirroring",
        "--scenario",
        toml_path.to_str().unwrap(),
        "--edgefront",
        EDGEFRONT,
        "--proxy-cpus",
        "0",
        "--json",
        json.to_str().unwrap(),
    ]
    .map(String::from)
    .to_vec();
    edgefront_bench::cli::run(&args).unwrap();
    let out: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&json).unwrap()).unwrap();
    assert_eq!(out["points"].as_array().unwrap().len(), 2, "{out}");
    assert_eq!(out["scenario"], "cli");
    // Usage mistakes.
    assert!(edgefront_bench::cli::run(&["mirroring".into()]).is_err());
    assert!(
        edgefront_bench::cli::run(&[
            "mirroring".into(),
            "--scenario".into(),
            toml_path.to_str().unwrap().into(),
        ])
        .is_err()
    );
    std::fs::write(&toml_path, "name = \"bad\"").unwrap();
    assert!(
        edgefront_bench::cli::run(&[
            "mirroring".into(),
            "--scenario".into(),
            toml_path.to_str().unwrap().into(),
            "--edgefront".into(),
            EDGEFRONT.into(),
        ])
        .is_err()
    );
    let _ = std::fs::remove_dir_all(&dir);
}
