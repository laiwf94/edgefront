//! The `edgefront-bench` command line.
//!
//! ```text
//! edgefront-bench run --scenario FILE [--scenario FILE]... --targets a,b [options]
//!     Runs each scenario against each target and writes
//!     <out>/<scenario>/<target>.json, then <out>/report.md. A FILE with
//!     [[scenarios]] runs each of them.
//!     --targets-dir DIR   default bench/targets
//!     --out DIR           default target/bench/<run>
//!     --run NAME          default <date>-<first scenario>
//!     --target-cpus N     CPUs per target, default 4
//!     --repeat N          run each scenario N times, writing <target>-<i>.json
//!     --machine TEXT      how the report names the machine
//!     --harness-image IMG default edgefront-bench/harness:local
//!     --rebuild           rebuild the images built from this repository
//! edgefront-bench report --results DIR... --out FILE [--title TEXT] [--intro FILE] [--limiter DIR]
//!     Renders every result under the DIRs into one Markdown report, repeated
//!     runs as their medians. --limiter DIR adds the limiter track's
//!     C-against-Rust section from DIR/pacer-port-*.json.
//! edgefront-bench gate --config bench/gates.toml --results DIR --machine CPU
//!                      [--binary FILE] [--baseline FILE] [--verdict FILE] [--summary FILE]
//!     Judges repeated gate runs against the committed baseline for the
//!     CPU model they ran on; exit 1 on a regression. With --plan, prints
//!     `committed` or `measure` (how that CPU model is judged), the
//!     baseline commit and the runs per side. See [`crate::gate`].
//! edgefront-bench baseline --config bench/gates.toml --results DIR... --machine CPU
//!                          --commit SHA [--out FILE]
//!     Records one CPU model's baseline from the pooled results (of --target,
//!     default the gate's target), keeping the other models' already there.
//! edgefront-bench validate FILE...
//!     Checks result files against bench/schema/result.schema.json.
//! edgefront-bench origin [--listen ADDR] [--delay DURATION]
//!     Serves /obj/<size>/<name> and the gRPC object method over HTTP/1.1
//!     and h2c, default on 0.0.0.0:9000, holding each object request for
//!     --delay (default none).
//! edgefront-bench load --scenario FILE [--name NAME] --target HOST:PORT --origin HOST:PORT
//!                      [--cgroup-root DIR] [--cgroup ID]...
//!     The load generator's side of a run, inside the network; prints JSON.
//!     --name picks one scenario of a file with [[scenarios]].
//! edgefront-bench limiter --scenario FILE [--c-bench BIN] [--json FILE]
//!     Limiter decisions per second, Rust and optionally libpacer's
//!     bench_limiter, at each thread count; prints a Markdown table.
//! edgefront-bench l4 --scenario FILE [--pacerd BIN] [--edgefront BIN] [--json FILE]
//!     The L4 proxy's bulk, latency and concurrent round trips, direct and
//!     through each proxy given; prints a Markdown table.
//! edgefront-bench http-limits --scenario FILE --limits FILE [--host HOST] [--result FILE]... [--json FILE]
//!     Replays a scenario's requests at their due times through the HTTP
//!     limits in FILE and prints how many it should admit and refuse,
//!     beside each run result's 2xx and 4xx counts.
//! edgefront-bench mirroring --scenario FILE --edgefront BIN [--proxy-cpus LIST] [--json FILE]
//!     The primary's latency through `edgefront proxy` with and without
//!     mirroring to a slow shadow, the modes taking turns; prints Markdown
//!     tables of every run and the summary. --proxy-cpus runs the proxy
//!     under `taskset -c LIST`. See [`crate::mirroring`].
//! edgefront-bench mirroring-pool [--baseline NAME] [--bound PCT] [--json FILE] FILE...
//!     Pools the rounds of several `mirroring --json` sets of one scenario
//!     and prints each mirrored mode's median p99 change against the
//!     baseline of its own round, with the interval of that median; with
//!     --bound, fails unless every interval's upper bound is at most PCT
//!     percent. See [`crate::mirroring::pool`].
//! edgefront-bench mirroring-quiet --max-spread PCT [--baseline NAME] FILE
//!     Whether a host probe (a `mirroring --json` run of only the
//!     baseline) is quiet: fails when its highest p99 is more than PCT
//!     percent above its lowest.
//! edgefront-bench resp --scenario FILE --redis-benchmark BIN [--edgefront BIN]
//!                      [--redis-server BIN [--redis-cell MODULE]] [--runs N]
//!                      [--server-cpus LIST] [--client-cpus LIST] [--json FILE]
//!     redis-benchmark's pipelined throughput and latency against
//!     `edgefront rls --redis` and redis-server (with redis-cell when its
//!     module is given), the targets taking turns; prints Markdown tables.
//!     See [`crate::resp`].
//! edgefront-bench overload --scenario FILE [--json FILE]
//!     Overload mode under synthetic CPU saturation, in process: the good
//!     clients' p50 and p99 and both kinds' goodput, with it off and on.
//! edgefront-bench disk-fill --target HOST:PORT --objects N --size BYTES [--json FILE]
//!     Asks a cache node for /obj/<size>/d1 to d<N> once each, in order,
//!     on one connection, so it stores them; prints what it was answered.
//! edgefront-bench disk-read --target HOST:PORT --objects N --size BYTES --streams N
//!                           --duration D [--warmup D] [--seed N] [--json FILE]
//!     Keeps --streams requests for those objects, drawn uniformly, on the
//!     wire for --duration after --warmup; prints the hit bytes per
//!     second, requests per second and latency as JSON.
//! edgefront-bench disk-scaling --one FILE --many FILE --disks N [--min RATIO] [--json FILE]
//!     The ratio of two disk-read runs' hit bytes per second, one disk
//!     against N, as a Markdown table; exit 1 below --min. See
//!     [`crate::diskread`].
//! edgefront-bench memory --keys N [--diffdrive BIN] [--difftest BIN] [--json FILE]
//!     Memory per tracked client of libpacer's table (through diffdrive)
//!     and edgefront-limiter's (through edgefront-difftest); prints a
//!     Markdown table.
//! ```
//!
//! Exit codes: 0 on success, 2 for bad usage, 1 when the work fails.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, SystemTime};

use crate::gate::{Baseline, GateConfig};
use crate::report::{self, BenchResult};
use crate::scenario::Scenario;
use crate::targets::{self, Docker, LoadOptions, Runner, RunnerConfig, Target};

/// The usage text.
pub const USAGE: &str = "usage: edgefront-bench run --scenario FILE... --targets NAME,... [--targets-dir DIR] [--out DIR] [--run NAME] [--target-cpus N] [--repeat N] [--machine TEXT] [--harness-image IMAGE] [--rebuild]
       edgefront-bench gate --config bench/gates.toml --results DIR --machine CPU [--baseline FILE] [--binary FILE] [--verdict FILE] [--summary FILE]
       edgefront-bench gate --config bench/gates.toml --machine CPU --plan
       edgefront-bench baseline --config bench/gates.toml --results DIR... --machine CPU --commit SHA [--target NAME] [--out FILE]
       edgefront-bench report --results DIR... --out FILE [--title TEXT] [--intro FILE] [--limiter DIR]
       edgefront-bench validate FILE...
       edgefront-bench origin [--listen ADDR] [--delay DURATION]
       edgefront-bench load --scenario FILE [--name NAME] --target HOST:PORT --origin HOST:PORT [--cgroup-root DIR] [--cgroup ID]...
       edgefront-bench limiter --scenario FILE [--c-bench BIN] [--json FILE]
       edgefront-bench l4 --scenario FILE [--pacerd BIN] [--edgefront BIN] [--json FILE]
       edgefront-bench disk-fill --target HOST:PORT --objects N --size BYTES [--json FILE]
       edgefront-bench disk-read --target HOST:PORT --objects N --size BYTES --streams N --duration D [--warmup D] [--seed N] [--json FILE]
       edgefront-bench disk-scaling --one FILE --many FILE --disks N [--min RATIO] [--json FILE]
       edgefront-bench memory --keys N [--diffdrive BIN] [--difftest BIN] [--json FILE]
       edgefront-bench mirroring --scenario FILE --edgefront BIN [--proxy-cpus LIST] [--json FILE]
       edgefront-bench mirroring-pool [--baseline NAME] [--bound PCT] [--json FILE] FILE...
       edgefront-bench mirroring-quiet --max-spread PCT [--baseline NAME] FILE
       edgefront-bench resp --scenario FILE --redis-benchmark BIN [--edgefront BIN] [--redis-server BIN [--redis-cell MODULE]] [--runs N] [--server-cpus LIST] [--client-cpus LIST] [--json FILE]
       edgefront-bench overload --scenario FILE [--json FILE]
       edgefront-bench http-limits --scenario FILE --limits FILE [--host HOST] [--result FILE]... [--json FILE]
";

/// Why a command failed.
#[derive(Debug, PartialEq, Eq)]
pub enum Failure {
    /// The arguments are wrong: exit 2.
    Usage(String),
    /// The work failed: exit 1.
    Failed(String),
}

impl Failure {
    /// The exit code.
    pub fn code(&self) -> ExitCode {
        match self {
            Failure::Usage(_) => ExitCode::from(2),
            Failure::Failed(_) => ExitCode::from(1),
        }
    }
}

fn usage(message: impl Into<String>) -> Failure {
    Failure::Usage(message.into())
}

fn failed(message: impl Into<String>) -> Failure {
    Failure::Failed(message.into())
}

/// The flags of one command: `--name value` pairs, `--switch`es and
/// positional arguments.
#[derive(Debug, Default)]
struct Flags {
    values: Vec<(String, String)>,
    switches: Vec<String>,
    positional: Vec<String>,
}

impl Flags {
    fn parse(args: &[String], valued: &[&str], switches: &[&str]) -> Result<Flags, Failure> {
        let mut flags = Flags::default();
        let mut i = 0;
        while i < args.len() {
            let arg = &args[i];
            if let Some(name) = arg.strip_prefix("--") {
                if switches.contains(&name) {
                    flags.switches.push(name.to_owned());
                } else if valued.contains(&name) {
                    let value = args
                        .get(i + 1)
                        .ok_or_else(|| usage(format!("--{name} needs a value")))?;
                    flags.values.push((name.to_owned(), value.clone()));
                    i += 1;
                } else {
                    return Err(usage(format!("unknown flag --{name}")));
                }
            } else {
                flags.positional.push(arg.clone());
            }
            i += 1;
        }
        Ok(flags)
    }

    fn all(&self, name: &str) -> Vec<&str> {
        self.values
            .iter()
            .filter(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
            .collect()
    }

    fn one(&self, name: &str) -> Result<Option<&str>, Failure> {
        match self.all(name).as_slice() {
            [] => Ok(None),
            [one] => Ok(Some(one)),
            _ => Err(usage(format!("--{name} is given more than once"))),
        }
    }

    fn required(&self, name: &str) -> Result<&str, Failure> {
        self.one(name)?
            .ok_or_else(|| usage(format!("--{name} is required")))
    }

    fn switch(&self, name: &str) -> bool {
        self.switches.iter().any(|s| s == name)
    }

    fn no_positional(&self) -> Result<(), Failure> {
        match self.positional.first() {
            Some(extra) => Err(usage(format!("unexpected argument {extra:?}"))),
            None => Ok(()),
        }
    }
}

/// Runs the command line `args` (without the program name).
pub fn run(args: &[String]) -> Result<(), Failure> {
    let (command, rest) = args.split_first().ok_or_else(|| usage("no command"))?;
    match command.as_str() {
        "run" => run_targets(rest),
        "report" => render_report(rest),
        "validate" => validate(rest),
        "gate" => gate(rest),
        "baseline" => baseline(rest),
        "origin" => serve_origin(rest),
        "load" => load(rest),
        "limiter" => limiter(rest),
        "l4" => l4(rest),
        "http-limits" => http_limits(rest),
        "overload" => overload(rest),
        "mirroring" => mirroring(rest),
        "mirroring-pool" => mirroring_pool(rest),
        "mirroring-quiet" => mirroring_quiet(rest),
        "resp" => resp(rest),
        "memory" => memory(rest),
        "disk-fill" => disk_fill(rest),
        "disk-read" => disk_read(rest),
        "disk-scaling" => disk_scaling(rest),
        "--help" | "help" => {
            print!("{USAGE}");
            Ok(())
        }
        other => Err(usage(format!("unknown command {other:?}"))),
    }
}

fn runtime() -> Result<tokio::runtime::Runtime, Failure> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| failed(format!("cannot start the runtime: {e}")))
}

fn read_scenario(path: &str) -> Result<Scenario, Failure> {
    Scenario::load(path).map_err(|e| failed(e.to_string()))
}

/// The repository root: the nearest directory above `start` holding
/// `bench/targets`.
fn find_root(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .find(|dir| dir.join("bench/targets").is_dir())
        .map(Path::to_path_buf)
}

fn run_targets(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(
        args,
        &[
            "scenario",
            "targets",
            "targets-dir",
            "out",
            "run",
            "target-cpus",
            "machine",
            "harness-image",
            "repeat",
        ],
        &["rebuild"],
    )?;
    flags.no_positional()?;
    let scenario_paths = flags.all("scenario");
    if scenario_paths.is_empty() {
        return Err(usage("--scenario is required"));
    }
    let names: Vec<&str> = flags
        .required("targets")?
        .split(',')
        .filter(|n| !n.is_empty())
        .collect();
    if names.is_empty() {
        return Err(usage("--targets names no target"));
    }
    let cwd = std::env::current_dir().map_err(|e| failed(e.to_string()))?;
    let root = find_root(&cwd).ok_or_else(|| {
        failed("run from inside the edgefront repository (no bench/targets above here)")
    })?;
    let targets_dir = flags
        .one("targets-dir")?
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("bench/targets"));
    let target_cpus = match flags.one("target-cpus")? {
        Some(n) => n.parse::<usize>().ok().filter(|n| *n > 0).ok_or_else(|| {
            usage(format!(
                "--target-cpus {n:?} must be a whole number above 0"
            ))
        })?,
        None => 4,
    };
    let repeat = match flags.one("repeat")? {
        Some(n) => n
            .parse::<usize>()
            .ok()
            .filter(|n| *n > 0)
            .ok_or_else(|| usage(format!("--repeat {n:?} must be a whole number above 0")))?,
        None => 1,
    };
    let mut scenarios: Vec<(Scenario, PathBuf)> = Vec::new();
    for path in &scenario_paths {
        for scenario in Scenario::load_all(path).map_err(|e| failed(e.to_string()))? {
            if scenarios.iter().any(|(s, _)| s.name == scenario.name) {
                return Err(usage(format!(
                    "two scenarios are named {:?}",
                    scenario.name
                )));
            }
            scenarios.push((scenario, PathBuf::from(path)));
        }
    }
    let all = Target::load_all(&targets_dir).map_err(failed)?;
    let mut targets = Vec::new();
    for name in &names {
        let target = all.iter().find(|t| t.name == *name).ok_or_else(|| {
            let known: Vec<&str> = all.iter().map(|t| t.name.as_str()).collect();
            usage(format!(
                "no target {name:?} in {} (there are: {})",
                targets_dir.display(),
                known.join(", ")
            ))
        })?;
        targets.push(target.clone());
    }
    let today = &report::rfc3339(SystemTime::now())[..10];
    let run_name = flags
        .one("run")?
        .map(str::to_owned)
        .unwrap_or_else(|| format!("{today}-{}", scenarios[0].0.name));
    let out = flags
        .one("out")?
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target/bench").join(&run_name));
    let command = ["edgefront-bench".to_owned(), "run".to_owned()]
        .into_iter()
        .chain(args.iter().cloned())
        .collect::<Vec<_>>()
        .join(" ");
    let config = RunnerConfig {
        root: root.clone(),
        target_cpus,
        harness_image: flags
            .one("harness-image")?
            .unwrap_or(targets::HARNESS_IMAGE)
            .to_owned(),
        run: run_name.clone(),
        out: out.clone(),
        machine: flags.one("machine")?.unwrap_or("").to_owned(),
        command,
        local_tag: targets::local_tag(&root),
        lock_wait: Duration::from_secs(3 * 3600),
        lock_poll: Duration::from_secs(5),
    };
    let mut runner = Runner::new(Docker, config).map_err(failed)?;
    eprintln!("edgefront-bench: preparing images");
    runner
        .prepare(&targets, flags.switch("rebuild"))
        .map_err(failed)?;
    let mut results = Vec::new();
    for (scenario, path) in &scenarios {
        // Repeats take turns across the targets, so a drift in the
        // machine during the run lands on all of them alike.
        for round in 1..=repeat {
            for target in round_order(&targets, round) {
                eprintln!(
                    "edgefront-bench: {} against {}{} ({:.0} s)",
                    scenario.name,
                    target.name,
                    if repeat > 1 {
                        format!(", run {round} of {repeat}")
                    } else {
                        String::new()
                    },
                    scenario.schedule().duration().as_secs_f64()
                );
                let stem = if repeat > 1 {
                    format!("{}-{round}", target.name)
                } else {
                    target.name.clone()
                };
                let result = runner
                    .run_as(scenario, path, target, &stem)
                    .map_err(failed)?;
                eprintln!("{}", summary(&result));
                results.push(result);
            }
        }
    }
    let text = report::render(&format!("Benchmark run {run_name}"), "", &results);
    let file = out.join("report.md");
    std::fs::write(&file, text).map_err(|e| failed(format!("{}: {e}", file.display())))?;
    eprintln!(
        "edgefront-bench: wrote {} results and {}",
        results.len(),
        file.display()
    );
    Ok(())
}

/// The targets in the order round `round` (from 1) runs them: as given in
/// odd rounds and reversed in even ones. Two targets then run ABBAAB..., so
/// neither always goes first, and a machine that drifts steadily (warming
/// up, a neighbour starting) favours neither side.
pub fn round_order<T>(targets: &[T], round: usize) -> impl Iterator<Item = &T> {
    let reverse = round.is_multiple_of(2);
    (0..targets.len()).map(move |i| {
        if reverse {
            &targets[targets.len() - 1 - i]
        } else {
            &targets[i]
        }
    })
}

/// One line about a result.
pub fn summary(result: &BenchResult) -> String {
    let m = &result.measured;
    format!(
        "  {}: {} req/s, p50 {:.3} ms, p99 {:.3} ms, p99.9 {:.3} ms, hit ratio {:.1}%, {} errors, {} in flight at peak, peak RSS {:.1} MiB, {:.1} CPU s, image {:.1} MiB",
        result.target.name,
        report::grouped(m.throughput_rps),
        m.latency.p50_ms,
        m.latency.p99_ms,
        m.latency.p999_ms,
        m.hit_ratio * 100.0,
        m.errors.connect + m.errors.timeout + m.errors.other + m.errors.grpc,
        m.peak_in_flight,
        result.resources.peak_rss_bytes as f64 / (1 << 20) as f64,
        result.resources.cpu_seconds,
        result.target.image_size_bytes as f64 / (1 << 20) as f64
    )
}

fn render_report(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(args, &["results", "out", "title", "intro", "limiter"], &[])?;
    flags.no_positional()?;
    let dirs = flags.all("results");
    if dirs.is_empty() {
        return Err(usage("--results is required"));
    }
    let out = flags.required("out")?;
    let mut results = Vec::new();
    for dir in &dirs {
        results.extend(report::load_dir(Path::new(dir)).map_err(failed)?);
    }
    if results.is_empty() {
        return Err(failed(format!("no results under {}", dirs.join(", "))));
    }
    let intro = match flags.one("intro")? {
        Some(path) => std::fs::read_to_string(path).map_err(|e| failed(format!("{path}: {e}")))?,
        None => String::new(),
    };
    let title = flags.one("title")?.unwrap_or("Benchmark report");
    let sections = match flags.one("limiter")? {
        Some(dir) => report::limiter_section(Path::new(dir)).map_err(failed)?,
        None => String::new(),
    };
    std::fs::write(out, report::render_with(title, &intro, &results, &sections))
        .map_err(|e| failed(format!("{out}: {e}")))?;
    Ok(())
}

fn gate(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(
        args,
        &[
            "config", "results", "baseline", "binary", "verdict", "summary", "machine",
        ],
        &["plan"],
    )?;
    flags.no_positional()?;
    let config = GateConfig::load(Path::new(flags.required("config")?)).map_err(failed)?;
    if flags.switch("plan") {
        println!("{}", config.plan_line(flags.required("machine")?));
        return Ok(());
    }
    let baseline_path = flags
        .one("baseline")?
        .unwrap_or(&config.baseline)
        .to_owned();
    let baseline = Baseline::load(Path::new(&baseline_path)).map_err(failed)?;
    let results = report::load_dir(Path::new(flags.required("results")?)).map_err(failed)?;
    let binary = match flags.one("binary")? {
        Some(path) => Some(
            std::fs::metadata(path)
                .map_err(|e| failed(format!("{path}: {e}")))?
                .len(),
        ),
        None => None,
    };
    let machine = flags.required("machine")?;
    let verdict =
        crate::gate::evaluate(&config, &baseline, machine, &results, binary).map_err(failed)?;
    let json = serde_json::to_string_pretty(&verdict).map_err(|e| failed(e.to_string()))?;
    if let Some(path) = flags.one("verdict")? {
        std::fs::write(path, format!("{json}\n")).map_err(|e| failed(format!("{path}: {e}")))?;
    }
    let markdown = verdict.markdown();
    if let Some(path) = flags.one("summary")? {
        std::fs::write(path, &markdown).map_err(|e| failed(format!("{path}: {e}")))?;
    }
    print!("{markdown}");
    if verdict.pass {
        Ok(())
    } else {
        Err(failed(format!(
            "the benchmark gate failed on {}",
            verdict.failing.join(", ")
        )))
    }
}

fn baseline(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(
        args,
        &["config", "results", "commit", "out", "machine", "target"],
        &[],
    )?;
    flags.no_positional()?;
    let config = GateConfig::load(Path::new(flags.required("config")?)).map_err(failed)?;
    let dirs = flags.all("results");
    if dirs.is_empty() {
        return Err(usage("--results is required"));
    }
    let mut results = Vec::new();
    for dir in dirs {
        results.extend(report::load_dir(Path::new(dir)).map_err(failed)?);
    }
    let out = flags.one("out")?.unwrap_or(&config.baseline).to_owned();
    // Another machine's samples already in the file are kept.
    let mut baseline = if Path::new(&out).exists() {
        Baseline::load(Path::new(&out)).map_err(failed)?
    } else {
        Baseline::new(&config)
    };
    let target = flags.one("target")?.unwrap_or(&config.target).to_owned();
    baseline
        .record_target(
            &config,
            &target,
            flags.required("machine")?,
            &results,
            flags.required("commit")?,
        )
        .map_err(failed)?;
    let json = serde_json::to_string_pretty(&baseline).map_err(|e| failed(e.to_string()))?;
    std::fs::write(&out, format!("{json}\n")).map_err(|e| failed(format!("{out}: {e}")))?;
    eprintln!("edgefront-bench: wrote {out}");
    Ok(())
}

fn validate(args: &[String]) -> Result<(), Failure> {
    if args.is_empty() {
        return Err(usage("validate needs at least one file"));
    }
    let mut problems = Vec::new();
    for path in args {
        match std::fs::read_to_string(path) {
            Ok(text) => {
                if let Err(e) = BenchResult::from_json(&text) {
                    problems.push(format!("{path}: {e}"));
                }
            }
            Err(e) => problems.push(format!("{path}: {e}")),
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(failed(problems.join("\n")))
    }
}

fn serve_origin(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(args, &["listen", "delay"], &[])?;
    flags.no_positional()?;
    let listen = flags.one("listen")?.unwrap_or("0.0.0.0:9000");
    let addr = listen
        .parse()
        .map_err(|_| usage(format!("--listen {listen:?} is not an address")))?;
    let delay = match flags.one("delay")? {
        None => Duration::ZERO,
        Some(text) => crate::scenario::parse_duration(text)
            .filter(|d| *d <= crate::scenario::MAX_ORIGIN_DELAY)
            .ok_or_else(|| usage(format!("--delay {text:?} is not a duration of 0 to 10s")))?,
    };
    runtime()?.block_on(async {
        let origin = crate::origin::Origin::bind_with_delay(addr, delay)
            .await
            .map_err(|e| failed(format!("cannot listen on {listen}: {e}")))?;
        eprintln!("edgefront-bench origin on {}", origin.addr());
        wait_for_signal().await;
        Ok(())
    })
}

async fn wait_for_signal() {
    #[cfg(unix)]
    {
        if let Ok(mut term) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

fn load(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(
        args,
        &[
            "scenario",
            "name",
            "target",
            "origin",
            "cgroup-root",
            "cgroup",
        ],
        &[],
    )?;
    flags.no_positional()?;
    let path = flags.required("scenario")?;
    let scenario = match flags.one("name")? {
        Some(name) => Scenario::load_named(path, name).map_err(|e| failed(e.to_string()))?,
        None => read_scenario(path)?,
    };
    let options = LoadOptions {
        target: flags.required("target")?.to_owned(),
        origin: flags.required("origin")?.to_owned(),
        cgroup_root: PathBuf::from(flags.one("cgroup-root")?.unwrap_or("/sys/fs/cgroup")),
        cgroups: flags.all("cgroup").into_iter().map(str::to_owned).collect(),
        ready_within: targets::READY_WITHIN,
    };
    let outcome = runtime()?
        .block_on(targets::load_and_measure(&scenario, &options))
        .map_err(failed)?;
    let json = serde_json::to_string(&outcome).map_err(|e| failed(e.to_string()))?;
    println!("{json}");
    Ok(())
}

/// Writes `value` as JSON to `path`, when one was given.
fn write_json<T: serde::Serialize>(path: Option<&str>, value: &T) -> Result<(), Failure> {
    let Some(path) = path else {
        return Ok(());
    };
    let json = serde_json::to_string_pretty(value).map_err(|e| failed(e.to_string()))?;
    std::fs::write(path, json + "\n").map_err(|e| failed(format!("{path}: {e}")))
}

fn read_text(path: &str) -> Result<String, Failure> {
    std::fs::read_to_string(path).map_err(|e| failed(format!("{path}: {e}")))
}

fn limiter(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(args, &["scenario", "c-bench", "json"], &[])?;
    flags.no_positional()?;
    let path = flags.required("scenario")?;
    let s = crate::limiter::Scenario::parse(&read_text(path)?)
        .map_err(|e| failed(format!("{path}: {e}")))?;
    let mut series = vec![crate::limiter::run_rust(&s)];
    if let Some(c) = flags.one("c-bench")? {
        series.push(crate::limiter::run_c(Path::new(c), &s).map_err(failed)?);
    }
    let report = crate::limiter::Report {
        scenario: s.name.clone(),
        threads: s.threads.clone(),
        series,
    };
    print!("{}", report.markdown());
    write_json(flags.one("json")?, &report)
}

fn overload(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(args, &["scenario", "json"], &[])?;
    flags.no_positional()?;
    let path = flags.required("scenario")?;
    let s = crate::overload::Scenario::parse(&read_text(path)?)
        .map_err(|e| failed(format!("{path}: {e}")))?;
    let report = crate::overload::Report {
        scenario: s.name.clone(),
        runs: vec![
            crate::overload::run(&s, false),
            crate::overload::run(&s, true),
        ],
    };
    print!("{}", report.markdown());
    write_json(flags.one("json")?, &report)
}

fn http_limits(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(args, &["scenario", "limits", "host", "result", "json"], &[])?;
    flags.no_positional()?;
    let path = flags.required("scenario")?;
    let s = Scenario::load(path).map_err(|e| failed(e.to_string()))?;
    let limits = flags.required("limits")?;
    let rules = read_text(limits)?;
    let host = flags.one("host")?.unwrap_or("origin");
    let e = crate::httplimits::expected(&s, &rules, host)
        .map_err(|e| failed(format!("{limits}: {e}")))?;
    let mut rows = Vec::new();
    for r in flags.all("result") {
        let text = read_text(r)?;
        let result: BenchResult =
            serde_json::from_str(&text).map_err(|e| failed(format!("{r}: {e}")))?;
        rows.push(crate::httplimits::compare(&e, &result));
    }
    print!("{}", crate::httplimits::markdown(&e, &rows));
    #[derive(serde::Serialize)]
    struct Out<'a> {
        expected: &'a crate::httplimits::Expected,
        results: &'a [crate::httplimits::Comparison],
    }
    write_json(
        flags.one("json")?,
        &Out {
            expected: &e,
            results: &rows,
        },
    )
}

fn l4(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(args, &["scenario", "pacerd", "edgefront", "json"], &[])?;
    flags.no_positional()?;
    let path = flags.required("scenario")?;
    let s = crate::l4proxy::Scenario::parse(&read_text(path)?)
        .map_err(|e| failed(format!("{path}: {e}")))?;
    let mut targets = vec![crate::l4proxy::Target::Direct];
    if let Some(p) = flags.one("pacerd")? {
        targets.push(crate::l4proxy::Target::Pacerd(PathBuf::from(p)));
    }
    if let Some(e) = flags.one("edgefront")? {
        targets.push(crate::l4proxy::Target::Edgefront(PathBuf::from(e)));
    }
    let work = std::env::temp_dir().join(format!("edgefront-bench-l4-{}", std::process::id()));
    let points = crate::l4proxy::run(&s, &targets, &work).map_err(failed);
    let _ = std::fs::remove_dir_all(&work);
    let points = points?;
    print!("{}", crate::l4proxy::markdown(&points));
    write_json(flags.one("json")?, &points)
}

fn mirroring(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(args, &["scenario", "edgefront", "proxy-cpus", "json"], &[])?;
    flags.no_positional()?;
    let path = flags.required("scenario")?;
    let bin = PathBuf::from(flags.required("edgefront")?);
    let mut s = crate::mirroring::Scenario::parse(&read_text(path)?)
        .map_err(|e| failed(format!("{path}: {e}")))?;
    if let Some(cpus) = flags.one("proxy-cpus")? {
        s.proxy_cpus = Some(cpus.to_owned());
    }
    let work = crate::mirroring::work_dir();
    let report = crate::mirroring::run(&s, &bin, &work, |p| {
        eprintln!(
            "round {} {}: p50 {:.0} us, p99 {:.0} us, p99.9 {:.0} us, {} failed, {:.3} copies per request",
            p.round + 1,
            p.mode,
            p.p50_us,
            p.p99_us,
            p.p999_us,
            p.failed,
            p.copies_per_request
        )
    });
    let _ = std::fs::remove_dir_all(&work);
    let report = report.map_err(failed)?;
    print!("{}", report.markdown());
    write_json(flags.one("json")?, &report)
}

/// The baseline mode's name in the mirroring scenarios.
const NO_MIRROR: &str = "no mirror";

fn percent(flags: &Flags, name: &str) -> Result<Option<f64>, Failure> {
    flags
        .one(name)?
        .map(|v| {
            v.trim_end_matches('%')
                .parse::<f64>()
                .ok()
                .filter(|p| p.is_finite())
                .ok_or_else(|| usage(format!("--{name} must be a percentage, not {v:?}")))
        })
        .transpose()
}

fn read_mirroring(path: &str) -> Result<crate::mirroring::Report, Failure> {
    serde_json::from_str(&read_text(path)?).map_err(|e| failed(format!("{path}: {e}")))
}

fn mirroring_pool(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(args, &["baseline", "bound", "json"], &[])?;
    if flags.positional.is_empty() {
        return Err(usage("mirroring-pool needs at least one mirroring.json"));
    }
    let base = flags.one("baseline")?.unwrap_or(NO_MIRROR);
    let bound = percent(&flags, "bound")?;
    let sets = flags
        .positional
        .iter()
        .map(|p| read_mirroring(p))
        .collect::<Result<Vec<_>, _>>()?;
    let pooled = crate::mirroring::pool(&sets, base).map_err(failed)?;
    print!(
        "{}",
        crate::mirroring::pooled_markdown(&pooled, bound.unwrap_or(2.0))
    );
    write_json(flags.one("json")?, &pooled)?;
    let Some(bound) = bound else {
        return Ok(());
    };
    let past: Vec<&str> = pooled
        .iter()
        .filter(|p| p.within(bound) != Some(true))
        .map(|p| p.mode.as_str())
        .collect();
    if past.is_empty() {
        Ok(())
    } else {
        Err(failed(format!(
            "upper bound not within {bound:+}%: {}",
            past.join("; ")
        )))
    }
}

fn mirroring_quiet(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(args, &["baseline", "max-spread"], &[])?;
    let [path] = flags.positional.as_slice() else {
        return Err(usage("mirroring-quiet needs one probe's mirroring.json"));
    };
    let base = flags.one("baseline")?.unwrap_or(NO_MIRROR);
    let max = percent(&flags, "max-spread")?.ok_or_else(|| usage("--max-spread is required"))?;
    let (p99, pct) = crate::mirroring::spread(&read_mirroring(path)?, base)
        .ok_or_else(|| failed(format!("{path}: no runs of {base:?}")))?;
    let list: Vec<String> = p99.iter().map(|v| format!("{v:.0}")).collect();
    let verdict = if pct <= max { "quiet" } else { "noisy" };
    println!(
        "{path}: p99 {} us, {pct:.0}% apart: {verdict} (at most {max}%)",
        list.join(", ")
    );
    if pct <= max {
        Ok(())
    } else {
        Err(failed(format!(
            "{path}: the host is noisy, p99 {pct:.0}% apart"
        )))
    }
}

/// A positive whole number flag.
fn count_flag(flags: &Flags, name: &str) -> Result<u64, Failure> {
    let text = flags.required(name)?;
    match text.parse::<u64>() {
        Ok(n) if n > 0 => Ok(n),
        _ => Err(usage(format!(
            "--{name} must be a positive whole number, not {text:?}"
        ))),
    }
}

/// A byte count flag: `65536` or `64KiB`.
fn size_flag(flags: &Flags, name: &str) -> Result<u64, Failure> {
    let text = flags.required(name)?;
    match crate::scenario::parse_size(text) {
        Some(n) if n > 0 => Ok(n),
        _ => Err(usage(format!(
            "--{name} must be a positive byte count, not {text:?}"
        ))),
    }
}

/// A duration flag, or `default` when it is not given.
fn duration_flag(
    flags: &Flags,
    name: &str,
    default: Option<Duration>,
) -> Result<Duration, Failure> {
    match flags.one(name)? {
        Some(text) => crate::scenario::parse_duration(text).ok_or_else(|| {
            usage(format!(
                "--{name} must be a duration such as 20s, not {text:?}"
            ))
        }),
        None => default.ok_or_else(|| usage(format!("--{name} is required"))),
    }
}

/// `--target` as a socket address.
fn target_flag(flags: &Flags) -> Result<std::net::SocketAddr, Failure> {
    let text = flags.required("target")?;
    std::net::ToSocketAddrs::to_socket_addrs(text)
        .ok()
        .and_then(|mut addrs| addrs.next())
        .ok_or_else(|| usage(format!("--target {text:?} is not HOST:PORT")))
}

fn disk_fill(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(args, &["target", "objects", "size", "json"], &[])?;
    flags.no_positional()?;
    let addr = target_flag(&flags)?;
    let objects = count_flag(&flags, "objects")?;
    let size = size_flag(&flags, "size")?;
    let fill = runtime()?
        .block_on(crate::diskread::fill(
            addr,
            objects,
            size,
            Duration::from_secs(10),
        ))
        .map_err(failed)?;
    println!(
        "{}",
        serde_json::to_string(&fill).map_err(|e| failed(e.to_string()))?
    );
    write_json(flags.one("json")?, &fill)
}

fn disk_read(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(
        args,
        &[
            "target", "objects", "size", "streams", "duration", "warmup", "seed", "json",
        ],
        &[],
    )?;
    flags.no_positional()?;
    let addr = target_flag(&flags)?;
    let streams = count_flag(&flags, "streams")?;
    if streams > crate::scenario::MAX_STREAMS as u64 {
        return Err(usage(format!(
            "--streams may be at most {}",
            crate::scenario::MAX_STREAMS
        )));
    }
    let settings = crate::diskread::Settings {
        objects: count_flag(&flags, "objects")?,
        size: size_flag(&flags, "size")?,
        streams: streams as usize,
        warmup: duration_flag(&flags, "warmup", Some(Duration::ZERO))?,
        duration: duration_flag(&flags, "duration", None)?,
        seed: match flags.one("seed")? {
            Some(text) => text
                .parse()
                .map_err(|_| usage(format!("--seed must be a whole number, not {text:?}")))?,
            None => 1,
        },
        timeout: Duration::from_secs(10),
    };
    if settings.duration.is_zero() {
        return Err(usage("--duration must be positive"));
    }
    let measure = runtime()?
        .block_on(crate::diskread::measure(addr, &settings))
        .map_err(failed)?;
    println!(
        "{}",
        serde_json::to_string(&measure).map_err(|e| failed(e.to_string()))?
    );
    write_json(flags.one("json")?, &measure)
}

fn disk_scaling(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(args, &["one", "many", "disks", "min", "json"], &[])?;
    flags.no_positional()?;
    let read = |name: &str| -> Result<crate::diskread::Measure, Failure> {
        let path = flags.required(name)?;
        serde_json::from_str(&read_text(path)?).map_err(|e| failed(format!("{path}: {e}")))
    };
    let disks = count_flag(&flags, "disks")?;
    let disks = u32::try_from(disks).map_err(|_| usage("--disks is too large"))?;
    let min = match flags.one("min")? {
        Some(text) => Some(
            text.parse::<f64>()
                .ok()
                .filter(|m| m.is_finite() && *m > 0.0)
                .ok_or_else(|| usage(format!("--min must be a positive ratio, not {text:?}")))?,
        ),
        None => None,
    };
    let scaling =
        crate::diskread::Scaling::new(disks, read("one")?, read("many")?).map_err(failed)?;
    print!("{}", scaling.markdown());
    write_json(flags.one("json")?, &scaling)?;
    match min {
        Some(min) if scaling.ratio < min => Err(failed(format!(
            "{disks} disks serve {:.2} times one disk's hit throughput, below {min}",
            scaling.ratio
        ))),
        _ => Ok(()),
    }
}

fn resp(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(
        args,
        &[
            "scenario",
            "edgefront",
            "redis-server",
            "redis-cell",
            "redis-benchmark",
            "runs",
            "server-cpus",
            "client-cpus",
            "json",
        ],
        &[],
    )?;
    flags.no_positional()?;
    let path = flags.required("scenario")?;
    let bench = PathBuf::from(flags.required("redis-benchmark")?);
    let mut s = crate::resp::Scenario::parse(&read_text(path)?)
        .map_err(|e| failed(format!("{path}: {e}")))?;
    if let Some(cpus) = flags.one("server-cpus")? {
        s.server_cpus = Some(cpus.to_owned());
    }
    if let Some(cpus) = flags.one("client-cpus")? {
        s.client_cpus = Some(cpus.to_owned());
    }
    if let Some(runs) = flags.one("runs")? {
        s.runs = runs
            .parse()
            .ok()
            .filter(|&n: &usize| n > 0)
            .ok_or_else(|| usage("--runs must be a positive number"))?;
    }
    let mut targets = Vec::new();
    if let Some(e) = flags.one("edgefront")? {
        targets.push(crate::resp::Target::Edgefront(PathBuf::from(e)));
    }
    let cell = flags.one("redis-cell")?.map(PathBuf::from);
    match flags.one("redis-server")? {
        Some(r) => targets.push(crate::resp::Target::Redis {
            server: PathBuf::from(r),
            cell,
        }),
        None if cell.is_some() => return Err(usage("--redis-cell needs --redis-server")),
        None => {}
    }
    if targets.is_empty() {
        return Err(usage("give --edgefront, --redis-server or both"));
    }
    let report = crate::resp::run(&s, &targets, &bench, |p| match &p.figures {
        Some(f) => eprintln!(
            "round {} {} {}: {:.0} a second, p50 {:.3} ms, p99 {:.3} ms",
            p.round + 1,
            p.target,
            p.command,
            f.rps,
            f.p50_ms,
            f.p99_ms
        ),
        None => eprintln!(
            "round {} {} {}: not answered",
            p.round + 1,
            p.target,
            p.command
        ),
    })
    .map_err(failed)?;
    print!("{}", report.markdown());
    write_json(flags.one("json")?, &report)
}

fn memory(args: &[String]) -> Result<(), Failure> {
    let flags = Flags::parse(args, &["keys", "diffdrive", "difftest", "json"], &[])?;
    flags.no_positional()?;
    let keys: u64 = flags
        .required("keys")?
        .parse()
        .map_err(|_| usage("--keys must be a number"))?;
    let mut ms = Vec::new();
    if let Some(d) = flags.one("diffdrive")? {
        ms.push(
            crate::memory::measure("libpacer (C)", std::process::Command::new(d), keys)
                .map_err(failed)?,
        );
    }
    if let Some(d) = flags.one("difftest")? {
        let mut cmd = std::process::Command::new(d);
        cmd.arg("pacer-rust-driver");
        ms.push(crate::memory::measure("edgefront-limiter (Rust)", cmd, keys).map_err(failed)?);
    }
    if ms.is_empty() {
        return Err(usage("give --diffdrive, --difftest or both"));
    }
    print!("{}", crate::memory::markdown(&ms));
    write_json(flags.one("json")?, &ms)
}

/// How long a whole run of `scenarios` against `targets` takes at least.
pub fn planned(scenarios: &[Scenario], targets: usize) -> Duration {
    scenarios
        .iter()
        .map(|s| s.schedule().duration())
        .sum::<Duration>()
        * targets as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("efb-cli-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn disk_scaling_reads_two_runs_and_holds_the_ratio_to_min() {
        let dir = scratch("disk-scaling");
        let measured = |mib: f64| crate::diskread::Measure {
            objects: 4096,
            object_bytes: 65536,
            streams: 32,
            seconds: 20.0,
            ok: 1000,
            hits: 1000,
            hit_bytes_per_sec: mib * 1048576.0,
            ..Default::default()
        };
        let one = dir.join("one.json");
        let many = dir.join("many.json");
        std::fs::write(&one, serde_json::to_string(&measured(16.0)).unwrap()).unwrap();
        std::fs::write(&many, serde_json::to_string(&measured(60.0)).unwrap()).unwrap();
        let out = dir.join("scaling.json");
        let args = |min: &str| {
            strings(&[
                "disk-scaling",
                "--one",
                one.to_str().unwrap(),
                "--many",
                many.to_str().unwrap(),
                "--disks",
                "4",
                "--min",
                min,
                "--json",
                out.to_str().unwrap(),
            ])
        };
        run(&args("3.5")).unwrap();
        let written: crate::diskread::Scaling =
            serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert!((written.ratio - 3.75).abs() < 1e-9);
        let err = run(&args("3.8")).unwrap_err();
        assert!(
            matches!(&err, Failure::Failed(m) if m.contains("3.75 times") && m.contains("below 3.8")),
            "{err:?}"
        );
        // Runs of different workloads are not compared.
        let mut other = measured(60.0);
        other.streams = 8;
        std::fs::write(&many, serde_json::to_string(&other).unwrap()).unwrap();
        assert!(matches!(run(&args("3.5")), Err(Failure::Failed(_))));
    }

    #[test]
    fn bad_usage_exits_2() {
        for args in [
            vec![],
            vec!["nope"],
            vec!["run"],
            vec!["run", "--scenario", "x"],
            vec!["run", "--scenario", "x", "--targets", ","],
            vec!["run", "--bogus"],
            vec!["run", "--scenario"],
            vec!["run", "extra"],
            vec!["report", "--results", "a"],
            vec!["report", "--out", "c"],
            vec!["validate"],
            vec!["origin", "--listen", "nowhere"],
            vec!["origin", "--delay", "soon"],
            vec!["origin", "--delay", "11s"],
            vec!["load", "--target", "x"],
            vec![
                "disk-fill",
                "--target",
                "127.0.0.1:1",
                "--objects",
                "0",
                "--size",
                "1",
            ],
            vec![
                "disk-fill",
                "--target",
                "nowhere",
                "--objects",
                "1",
                "--size",
                "1",
            ],
            vec![
                "disk-fill",
                "--target",
                "127.0.0.1:1",
                "--objects",
                "1",
                "--size",
                "big",
            ],
            vec![
                "disk-read",
                "--target",
                "127.0.0.1:1",
                "--objects",
                "1",
                "--size",
                "1",
                "--streams",
                "1",
            ],
            vec![
                "disk-read",
                "--target",
                "127.0.0.1:1",
                "--objects",
                "1",
                "--size",
                "1",
                "--streams",
                "1",
                "--duration",
                "0s",
            ],
            vec![
                "disk-read",
                "--target",
                "127.0.0.1:1",
                "--objects",
                "1",
                "--size",
                "1",
                "--streams",
                "1",
                "--duration",
                "1s",
                "--seed",
                "-1",
            ],
            vec!["disk-scaling", "--one", "a", "--many", "b"],
            vec![
                "disk-scaling",
                "--one",
                "a",
                "--many",
                "b",
                "--disks",
                "4",
                "--min",
                "x",
            ],
        ] {
            let err = run(&strings(&args)).unwrap_err();
            assert!(matches!(err, Failure::Usage(_)), "{args:?}: {err:?}");
            assert_eq!(err.code(), ExitCode::from(2));
        }
        assert_eq!(failed("x").code(), ExitCode::from(1));
        run(&strings(&["--help"])).unwrap();
    }

    #[test]
    fn mirroring_pool_and_quiet_read_sets_and_judge_them() {
        let dir = scratch("mirroring-pool");
        let data = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/benchmarks/data/mirroring/2026-12-24"
        );
        let slow = [
            format!("{data}/slow/mirroring.json"),
            format!("{data}/slow-2/mirroring.json"),
        ];
        let fast = format!("{data}/fast/mirroring.json");
        let out = dir.join("pooled.json");
        let s = |v: &str| v.to_owned();
        // 24 December's slow shadow: upper bounds +3.001% (10%) and +2.54% (100%).
        let mut args = vec![s("mirroring-pool"), s("--json"), out.display().to_string()];
        args.extend(slow.iter().cloned());
        run(&args).unwrap();
        let pooled: Vec<crate::mirroring::Pooled> =
            serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
        assert_eq!(pooled.len(), 2);
        assert_eq!(pooled[0].rounds, 40);
        args.extend([s("--bound"), s("3.0%")]);
        let err = run(&args).unwrap_err();
        assert!(
            matches!(&err, Failure::Failed(m) if m.ends_with("not within +3%: slow shadow, 10%")),
            "{err:?}"
        );
        args.pop();
        args.push(s("3.5"));
        run(&args).unwrap();
        // Sets of two scenarios, a set that is not JSON, a missing file.
        let err = run(&strings(&["mirroring-pool", &slow[0], &fast])).unwrap_err();
        assert!(
            matches!(&err, Failure::Failed(m) if m.contains("scenario")),
            "{err:?}"
        );
        let junk = dir.join("junk.json");
        std::fs::write(&junk, "{}").unwrap();
        let junk = junk.display().to_string();
        assert!(matches!(
            run(&strings(&["mirroring-pool", &junk])),
            Err(Failure::Failed(_))
        ));
        assert!(matches!(
            run(&strings(&["mirroring-pool", "/nonexistent.json"])),
            Err(Failure::Failed(_))
        ));

        // 24 December's third probe, 131 to 149 us: quiet at 15%, not at 10%.
        let probe = format!("{data}/probe-3.json");
        run(&strings(&["mirroring-quiet", "--max-spread", "15", &probe])).unwrap();
        let err = run(&strings(&["mirroring-quiet", "--max-spread", "10", &probe])).unwrap_err();
        assert!(
            matches!(&err, Failure::Failed(m) if m.contains("noisy")),
            "{err:?}"
        );
        let err = run(&strings(&[
            "mirroring-quiet",
            "--max-spread",
            "15",
            "--baseline",
            "nothing",
            &probe,
        ]))
        .unwrap_err();
        assert!(
            matches!(&err, Failure::Failed(m) if m.contains("no runs")),
            "{err:?}"
        );

        for args in [
            vec!["mirroring-pool"],
            vec!["mirroring-pool", "--bound", "two", &probe],
            vec!["mirroring-pool", "--bound", "inf", &probe],
            vec!["mirroring-quiet", &probe],
            vec!["mirroring-quiet", "--max-spread", "15"],
            vec!["mirroring-quiet", "--max-spread", "15", &probe, &probe],
        ] {
            let err = run(&strings(&args)).unwrap_err();
            assert!(matches!(err, Failure::Usage(_)), "{args:?}: {err:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn resp_checks_its_flags_then_runs() {
        let scenario = concat!(env!("CARGO_MANIFEST_DIR"), "/scenarios/resp.toml");
        let base = [
            "resp",
            "--scenario",
            scenario,
            "--redis-benchmark",
            "/nonexistent/rb",
        ];
        for extra in [
            &[][..],
            &["--runs", "0"],
            &["--edgefront", "e", "--runs", "x"],
            &["--redis-cell", "cell.so"],
            &["--edgefront", "e", "extra"],
        ] {
            let mut args = base.to_vec();
            args.extend_from_slice(extra);
            let err = run(&strings(&args)).unwrap_err();
            assert!(matches!(err, Failure::Usage(_)), "{extra:?}: {err:?}");
        }
        let err = run(&strings(&["resp", "--scenario", scenario])).unwrap_err();
        assert!(matches!(err, Failure::Usage(_)), "{err:?}");
        // A scenario that does not parse, then servers that cannot start,
        // fail the work.
        let dir = scratch("resp");
        let bad = dir.join("bad.toml");
        std::fs::write(&bad, "name = \"x\"\n").unwrap();
        let bad = bad.to_str().unwrap();
        let err = run(&strings(&[
            "resp",
            "--scenario",
            bad,
            "--redis-benchmark",
            "rb",
            "--edgefront",
            "e",
        ]))
        .unwrap_err();
        assert!(matches!(err, Failure::Failed(_)), "{err:?}");
        let mut args = base.to_vec();
        args.extend_from_slice(&[
            "--edgefront",
            "/nonexistent/edgefront",
            "--redis-server",
            "/nonexistent/redis-server",
            "--redis-cell",
            "cell.so",
            "--runs",
            "1",
            "--server-cpus",
            "0",
            "--client-cpus",
            "0",
        ]);
        let err = run(&strings(&args)).unwrap_err();
        assert!(matches!(err, Failure::Failed(_)), "{err:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_checks_its_inputs_before_touching_docker() {
        // An unreadable scenario fails.
        let err = run(&strings(&[
            "run",
            "--scenario",
            "/no/such.toml",
            "--targets",
            "varnish",
        ]))
        .unwrap_err();
        assert!(matches!(err, Failure::Failed(_)), "{err:?}");
        let scenario = format!(
            "{}/../../bench/scenarios/cache-hit.toml",
            env!("CARGO_MANIFEST_DIR")
        );
        let err = run(&strings(&[
            "run",
            "--scenario",
            &scenario,
            "--targets",
            "nonesuch",
        ]))
        .unwrap_err();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("no target \"nonesuch\"") && m.contains("varnish")),
            "{err:?}"
        );
        let err = run(&strings(&[
            "run",
            "--scenario",
            &scenario,
            "--targets",
            "varnish",
            "--target-cpus",
            "0",
        ]))
        .unwrap_err();
        assert!(matches!(err, Failure::Usage(_)));
        assert!(find_root(Path::new("/")).is_none());
    }

    #[test]
    fn validates_and_renders_result_files() {
        let dir = scratch("report");
        let result = crate::report::tests::sample("varnish", "cache", "cache-hit");
        std::fs::create_dir_all(dir.join("results/cache-hit")).unwrap();
        let good = dir.join("results/cache-hit/varnish.json");
        std::fs::write(&good, result.to_json().unwrap()).unwrap();
        let good = good.display().to_string();
        run(&strings(&["validate", &good])).unwrap();
        let bad = dir.join("bad.json");
        std::fs::write(&bad, "{\"schema\": 1}").unwrap();
        let err = run(&strings(&[
            "validate",
            &good,
            &bad.display().to_string(),
            "/no/such.json",
        ]))
        .unwrap_err();
        assert!(
            matches!(&err, Failure::Failed(m) if m.contains("bad.json") && m.contains("such.json")),
            "{err:?}"
        );

        let intro = dir.join("intro.md");
        std::fs::write(&intro, "Hello.\n").unwrap();
        let out = dir.join("report.md");
        run(&strings(&[
            "report",
            "--results",
            &dir.join("results").display().to_string(),
            "--out",
            &out.display().to_string(),
            "--title",
            "T",
            "--intro",
            &intro.display().to_string(),
        ]))
        .unwrap();
        let text = std::fs::read_to_string(&out).unwrap();
        assert!(text.starts_with("# T\n\nHello.\n") && text.contains("| varnish |"));
        std::fs::create_dir_all(dir.join("empty")).unwrap();
        let err = run(&strings(&[
            "report",
            "--results",
            &dir.join("empty").display().to_string(),
            "--out",
            "x",
        ]))
        .unwrap_err();
        assert!(matches!(&err, Failure::Failed(m) if m.contains("no results")));
        let err = run(&strings(&[
            "report",
            "--results",
            &dir.join("results").display().to_string(),
            "--out",
            "x",
            "--intro",
            "/no/intro",
        ]))
        .unwrap_err();
        assert!(matches!(err, Failure::Failed(_)));
        // The limiter track's section, from the committed results.
        let data = env!("CARGO_MANIFEST_DIR").to_owned() + "/../../docs/benchmarks/data";
        run(&strings(&[
            "report",
            "--results",
            &dir.join("results").display().to_string(),
            "--out",
            &out.display().to_string(),
            "--limiter",
            &data,
        ]))
        .unwrap();
        let text = std::fs::read_to_string(&out).unwrap();
        assert!(text.contains("## Limiter") && text.contains("| shared-gcra | Rust / C |"));
        let err = run(&strings(&[
            "report",
            "--results",
            &dir.join("results").display().to_string(),
            "--out",
            "x",
            "--limiter",
            "/no/such",
        ]))
        .unwrap_err();
        assert!(matches!(&err, Failure::Failed(m) if m.contains("pacer-port-decisions.json")));
        assert!(summary(&result).contains("varnish: 1,000 req/s"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn disk_fill_and_disk_read_load_a_server_and_write_json() {
        let dir = scratch("disk-read");
        let rt = runtime().unwrap();
        // The origin stands in for the node: every answer is a 200 and
        // none is a hit, which is all these commands need to run.
        let origin = rt
            .block_on(crate::origin::Origin::bind("127.0.0.1:0".parse().unwrap()))
            .unwrap();
        let addr = origin.addr().to_string();
        let fill_json = dir.join("fill.json");
        let args = strings(&[
            "disk-fill",
            "--target",
            &addr,
            "--objects",
            "20",
            "--size",
            "1KiB",
            "--json",
            fill_json.to_str().unwrap(),
        ]);
        std::thread::spawn(move || run(&args))
            .join()
            .unwrap()
            .unwrap();
        let fill: crate::diskread::Fill =
            serde_json::from_str(&std::fs::read_to_string(&fill_json).unwrap()).unwrap();
        assert_eq!((fill.ok, fill.hits, fill.errors), (20, 0, 0));
        let read_json = dir.join("read.json");
        let args = strings(&[
            "disk-read",
            "--target",
            &addr,
            "--objects",
            "20",
            "--size",
            "1024",
            "--streams",
            "2",
            "--warmup",
            "50ms",
            "--duration",
            "200ms",
            "--seed",
            "3",
            "--json",
            read_json.to_str().unwrap(),
        ]);
        std::thread::spawn(move || run(&args))
            .join()
            .unwrap()
            .unwrap();
        let read: crate::diskread::Measure =
            serde_json::from_str(&std::fs::read_to_string(&read_json).unwrap()).unwrap();
        assert!(read.ok > 0 && read.errors == 0, "{read:?}");
        assert_eq!((read.hits, read.streams, read.object_bytes), (0, 2, 1024));
        assert!(origin.stats().requests >= 20 + read.ok);
        // Nothing listening: disk-read fails.
        let gone = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().to_string()
        };
        let args = strings(&[
            "disk-read",
            "--target",
            &gone,
            "--objects",
            "5",
            "--size",
            "10",
            "--streams",
            "1",
            "--duration",
            "100ms",
        ]);
        let err = std::thread::spawn(move || run(&args))
            .join()
            .unwrap()
            .unwrap_err();
        assert!(matches!(err, Failure::Failed(_)), "{err:?}");
    }

    #[test]
    fn load_runs_against_a_local_origin_and_fails_cleanly() {
        let dir = scratch("load");
        let scenario = dir.join("s.toml");
        std::fs::write(
            &scenario,
            "name = \"s\"\nconnections = 2\n[load]\nrate = 50\nduration = \"200ms\"\n[keys]\ncount = 5\nzipf = 1.0\nhit_ratio = 0.0\n[[objects]]\nsize = 10\nweight = 1\n",
        )
        .unwrap();
        let scenario = scenario.display().to_string();
        let rt = runtime().unwrap();
        let origin = rt
            .block_on(crate::origin::Origin::bind("127.0.0.1:0".parse().unwrap()))
            .unwrap();
        let addr = origin.addr().to_string();
        // `load` builds its own runtime, so run it off this one's threads.
        let args = strings(&[
            "load",
            "--scenario",
            &scenario,
            "--target",
            &addr,
            "--origin",
            &addr,
        ]);
        std::thread::spawn(move || run(&args))
            .join()
            .unwrap()
            .unwrap();
        let args = strings(&[
            "load",
            "--scenario",
            &scenario,
            "--target",
            "no-such-host.invalid:1",
            "--origin",
            &addr,
        ]);
        let err = std::thread::spawn(move || run(&args))
            .join()
            .unwrap()
            .unwrap_err();
        assert!(matches!(err, Failure::Failed(_)));
        let err = run(&strings(&[
            "load",
            "--scenario",
            "/no/such",
            "--target",
            "a:1",
            "--origin",
            "b:1",
        ]))
        .unwrap_err();
        assert!(matches!(err, Failure::Failed(_)));

        // One scenario of a file of several, by name.
        let several = dir.join("several.toml");
        std::fs::write(
            &several,
            "connections = 2\nprotocol = \"http2\"\n[load]\nrate = 50\nduration = \"200ms\"\n[keys]\ncount = 5\nzipf = 1.0\nhit_ratio = 0.0\n[[objects]]\nsize = 10\n[[scenarios]]\nname = \"a\"\n[[scenarios]]\nname = \"b\"\nrequests = \"grpc\"\n",
        )
        .unwrap();
        let several = several.display().to_string();
        for (name, ok) in [("b", true), ("c", false)] {
            let args = strings(&[
                "load",
                "--scenario",
                &several,
                "--name",
                name,
                "--target",
                &addr,
                "--origin",
                &addr,
            ]);
            let result = std::thread::spawn(move || run(&args)).join().unwrap();
            assert_eq!(result.is_ok(), ok, "{name}: {result:?}");
        }
        // Without --name, a file of several is refused.
        let args = strings(&[
            "load",
            "--scenario",
            &several,
            "--target",
            &addr,
            "--origin",
            &addr,
        ]);
        let err = std::thread::spawn(move || run(&args))
            .join()
            .unwrap()
            .unwrap_err();
        assert!(
            matches!(&err, Failure::Failed(m) if m.contains("load_all")),
            "{err:?}"
        );
        // run reads every scenario of it, and refuses two of one name.
        let err = run(&strings(&[
            "run",
            "--scenario",
            &several,
            "--scenario",
            &several,
            "--targets",
            "varnish",
        ]))
        .unwrap_err();
        assert!(
            matches!(&err, Failure::Usage(m) if m.contains("two scenarios are named \"a\"")),
            "{err:?}"
        );
        drop(origin);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_origin_serves_with_a_delay() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let args = strings(&["origin", "--listen", &addr.to_string(), "--delay", "150ms"]);
        // It serves until a signal; this thread is left to the process.
        std::thread::spawn(move || run(&args));
        let rt = runtime().unwrap();
        rt.block_on(async {
            crate::client::wait_ready_over(
                addr,
                "/__origin/healthz",
                Duration::from_secs(10),
                None,
            )
            .await
            .unwrap();
            let start = std::time::Instant::now();
            crate::client::get(addr, "/obj/1/k1", Duration::from_secs(5))
                .await
                .unwrap();
            assert!(start.elapsed() >= Duration::from_millis(150));
        });
    }

    #[test]
    fn the_origin_refuses_a_taken_port() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        let err = run(&strings(&["origin", "--listen", &addr])).unwrap_err();
        assert!(
            matches!(&err, Failure::Failed(m) if m.contains("cannot listen")),
            "{err:?}"
        );
    }

    #[test]
    fn repeats_alternate_which_target_goes_first() {
        let order: Vec<&str> = (1..=4)
            .flat_map(|round| round_order(&["this", "base"], round).copied())
            .collect();
        assert_eq!(
            order,
            [
                "this", "base", "base", "this", "this", "base", "base", "this"
            ]
        );
        let one: Vec<_> = round_order(&[1], 2).copied().collect();
        assert_eq!(one, [1]);
        assert_eq!(round_order::<u8>(&[], 1).count(), 0);
    }

    #[test]
    fn a_run_plan_adds_up() {
        let s = Scenario::load(format!(
            "{}/../../bench/scenarios/cache-hit.toml",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap();
        assert_eq!(planned(&[s], 2), Duration::from_secs(140));
    }

    #[test]
    fn records_a_baseline_and_gates_against_it() {
        let dir = scratch("gate");
        let write = |sub: &str, p99s: &[f64]| {
            let d = dir.join(sub).join("gate");
            std::fs::create_dir_all(&d).unwrap();
            for (i, p99) in p99s.iter().enumerate() {
                let mut r = crate::report::tests::sample("edgefront", "cache", "gate");
                r.measured.latency.p99_ms = *p99;
                std::fs::write(d.join(format!("edgefront-{i}.json")), r.to_json().unwrap())
                    .unwrap();
            }
            dir.join(sub).display().to_string()
        };
        let base = write("base", &[1.0, 1.01, 0.99, 1.02, 0.98]);
        let same = write("same", &[1.0, 1.02, 0.99, 1.01, 0.98]);
        let slow = write("slow", &[1.2, 1.21, 1.19, 1.22, 1.18]);
        let config = dir.join("gates.toml");
        let baseline = dir.join("baseline.json").display().to_string();
        std::fs::write(
            &config,
            format!(
                "scenario = \"bench/ci/gate.toml\"\ntarget = \"edgefront\"\ntarget_cpus = 1\nruns = 5\np_value = 0.01\nbaseline = \"{baseline}\"\nbaseline_commit = \"0f4230eb560a25a1e5e06d27b6a9d206d949de1b\"\n[metrics.p99_ms]\nbetter = \"lower\"\ntolerance = 0.05\n[ceilings]\nbinary_bytes = 100\n"
            ),
        )
        .unwrap();
        let config = config.display().to_string();
        let ok = |args: &[&str]| run(&strings(args)).unwrap();
        let err = |args: &[&str]| run(&strings(args)).unwrap_err();
        ok(&[
            "baseline",
            "--config",
            &config,
            "--results",
            &base,
            "--machine",
            "cpu",
            "--commit",
            "abc",
        ]);
        // A second model joins the file without replacing the first, pooled
        // over two result directories.
        ok(&[
            "baseline",
            "--config",
            &config,
            "--results",
            &base,
            "--results",
            &same,
            "--machine",
            "other",
            "--commit",
            "abc",
        ]);
        let recorded = Baseline::load(Path::new(&baseline)).unwrap();
        assert_eq!(recorded.machines.len(), 2);
        ok(&["gate", "--config", &config, "--machine", "cpu", "--plan"]);
        let e = err(&[
            "baseline",
            "--config",
            &config,
            "--results",
            &base,
            "--machine",
            "x",
            "--commit",
            "x",
            "--target",
            "nope",
        ]);
        assert!(
            matches!(&e, Failure::Failed(m) if m.contains("against nope")),
            "{e:?}"
        );
        assert_eq!(recorded.machines["other"].samples["p99_ms"].len(), 10);
        let binary = dir.join("binary");
        std::fs::write(&binary, [0u8; 10]).unwrap();
        let binary = binary.display().to_string();
        let verdict = dir.join("verdict.json").display().to_string();
        let summary_file = dir.join("summary.md").display().to_string();
        ok(&[
            "gate",
            "--config",
            &config,
            "--results",
            &same,
            "--machine",
            "cpu",
            "--binary",
            &binary,
            "--verdict",
            &verdict,
            "--summary",
            &summary_file,
        ]);
        assert!(
            std::fs::read_to_string(&verdict)
                .unwrap()
                .contains("\"pass\": true")
        );
        assert!(
            std::fs::read_to_string(&summary_file)
                .unwrap()
                .contains("Benchmark gate: pass")
        );
        let e = err(&[
            "gate",
            "--config",
            &config,
            "--results",
            &slow,
            "--machine",
            "cpu",
            "--binary",
            &binary,
        ]);
        assert!(
            matches!(&e, Failure::Failed(m) if m.contains("failed on p99_ms")),
            "{e:?}"
        );
        let e = err(&[
            "gate",
            "--config",
            &config,
            "--results",
            &same,
            "--machine",
            "cpu",
            "--binary",
            "/no/binary",
        ]);
        assert!(matches!(e, Failure::Failed(_)));
        let e = err(&[
            "gate",
            "--config",
            &config,
            "--results",
            &same,
            "--machine",
            "cpu",
        ]);
        assert!(
            matches!(&e, Failure::Failed(m) if m.contains("--binary")),
            "{e:?}"
        );
        let e = err(&["gate", "--config", &config, "--results", &same]);
        assert!(matches!(e, Failure::Usage(_)), "{e:?}");
        let e = err(&[
            "baseline",
            "--config",
            &config,
            "--machine",
            "x",
            "--commit",
            "x",
        ]);
        assert!(matches!(e, Failure::Usage(_)), "{e:?}");
        let e = err(&[
            "gate",
            "--config",
            "/no/gates.toml",
            "--results",
            &same,
            "--machine",
            "cpu",
        ]);
        assert!(matches!(e, Failure::Failed(_)));
        let none = dir.join("none").display().to_string();
        let e = err(&[
            "baseline",
            "--config",
            &config,
            "--results",
            &none,
            "--machine",
            "x",
            "--commit",
            "x",
        ]);
        assert!(matches!(e, Failure::Failed(_)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn repeat_must_be_a_count() {
        let scenario = format!(
            "{}/../../bench/scenarios/cache-hit.toml",
            env!("CARGO_MANIFEST_DIR")
        );
        let err = run(&strings(&[
            "run",
            "--scenario",
            &scenario,
            "--targets",
            "varnish",
            "--repeat",
            "0",
        ]))
        .unwrap_err();
        assert!(matches!(err, Failure::Usage(_)), "{err:?}");
    }
}
