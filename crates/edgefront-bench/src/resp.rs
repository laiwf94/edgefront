//! The Redis front end under `redis-benchmark`: limiter week 11's
//! throughput and latency check, edgefront against Redis.
//!
//! Each target is a server on loopback that `redis-benchmark` (the tool
//! Redis ships, the binary given) loads with one command at a time,
//! pipelined:
//!
//! - **edgefront**: `edgefront rls --redis` (the binary given), its Redis
//!   front end answering from the keyspace in the process;
//! - **Redis**: `redis-server` (the binary given) with persistence off,
//!   and with redis-cell loaded when its module is given, so it answers
//!   `CL.THROTTLE` too.
//!
//! The scenario's `[[commands]]` are what each run sends, each with a
//! `__rand_int__` in its key that `redis-benchmark` replaces with a
//! number under `keys`, so the servers keep a key per client. A command
//! marked `cell = true` is redis-cell's: Redis runs it only with the
//! module, and without it the run records it as skipped. Before each
//! measured run, the harness sends the command once itself and checks
//! the answer is not an error, since `redis-benchmark` counts an error
//! answer as a request like any other.
//!
//! A round starts each target once, fresh, and runs every command against
//! it: `warmup_requests` first, unmeasured, then `requests` measured,
//! from `clients` connections with `pipeline` commands in flight on each
//! (`-P`) and `threads` threads of `redis-benchmark`. Round `r` starts
//! with target `r mod targets`, so drift in the machine falls on every
//! target alike. Each run records `redis-benchmark`'s own throughput and
//! latency percentiles (with pipelining, each command's latency runs from
//! when its pipeline was sent to when its answer was read), and the
//! server's CPU seconds over the measured requests and its peak resident
//! memory, from `/proc`. The summary is each target and command's median
//! over the rounds.
//!
//! `server_cpus` and `client_cpus` are `taskset -c` lists that keep the
//! server and the load on their own CPUs.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::mirroring::{cpu_secs, median, peak_rss_kib};

/// The scenario, as read from TOML.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub name: String,
    /// Measured requests of each command in each run (`-n`).
    pub requests: u64,
    /// Unmeasured requests sent first in each run.
    #[serde(default)]
    pub warmup_requests: u64,
    /// Connections (`-c`).
    pub clients: u32,
    /// Commands in flight on each connection (`-P`).
    pub pipeline: u32,
    /// `redis-benchmark` threads (`--threads`).
    pub threads: u32,
    /// The range `__rand_int__` is drawn from (`-r`).
    pub keys: u64,
    /// Rounds: runs of every target.
    pub runs: usize,
    /// Redis's `io-threads`; 1 is its default, one thread.
    #[serde(default = "one_thread")]
    pub redis_io_threads: u32,
    /// A `taskset -c` CPU list for the server.
    #[serde(default)]
    pub server_cpus: Option<String>,
    /// A `taskset -c` CPU list for `redis-benchmark`.
    #[serde(default)]
    pub client_cpus: Option<String>,
    pub commands: Vec<BenchCommand>,
}

fn one_thread() -> u32 {
    1
}

/// One command a run sends.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BenchCommand {
    /// How the report names it.
    pub name: String,
    /// The command and its arguments, `__rand_int__` in the key.
    pub args: Vec<String>,
    /// A redis-cell command: Redis answers it only with the module.
    #[serde(default)]
    pub cell: bool,
}

impl Scenario {
    /// Parses and checks a scenario.
    pub fn parse(text: &str) -> Result<Self, String> {
        let s: Scenario = toml::from_str(text).map_err(|e| e.to_string().trim_end().to_owned())?;
        s.check()?;
        Ok(s)
    }

    fn check(&self) -> Result<(), String> {
        if self.requests == 0
            || self.clients == 0
            || self.pipeline == 0
            || self.threads == 0
            || self.keys == 0
            || self.runs == 0
            || self.redis_io_threads == 0
        {
            return Err(
                "requests, clients, pipeline, threads, keys, runs and redis_io_threads must be at least 1"
                    .into(),
            );
        }
        if self.commands.is_empty() {
            return Err("at least one command is needed".into());
        }
        for (i, c) in self.commands.iter().enumerate() {
            if c.name.is_empty() || self.commands[..i].iter().any(|o| o.name == c.name) {
                return Err(format!(
                    "command names must be unique and not empty: {:?}",
                    c.name
                ));
            }
            if c.args.is_empty() || c.args.iter().any(String::is_empty) {
                return Err(format!(
                    "command {:?}: args must be a command and its non-empty arguments",
                    c.name
                ));
            }
            if !c.args.iter().any(|a| a.contains(RAND)) {
                return Err(format!(
                    "command {:?}: one argument must hold {RAND}, so each client has its key",
                    c.name
                ));
            }
        }
        Ok(())
    }

    /// `redis-benchmark`'s arguments for `requests` of `cmd` to `addr`.
    pub fn benchmark_args(
        &self,
        cmd: &BenchCommand,
        addr: SocketAddr,
        requests: u64,
    ) -> Vec<String> {
        let mut a: Vec<String> = vec![
            "-h".into(),
            addr.ip().to_string(),
            "-p".into(),
            addr.port().to_string(),
            "-n".into(),
            requests.to_string(),
            "-c".into(),
            self.clients.to_string(),
            "-P".into(),
            self.pipeline.to_string(),
            "-r".into(),
            self.keys.to_string(),
            "--threads".into(),
            self.threads.to_string(),
            "--csv".into(),
        ];
        a.extend(cmd.args.iter().cloned());
        a
    }

    /// Round `round`'s targets, rotated so each leads in turn.
    pub fn round<'a>(&self, targets: &'a [Target], round: usize) -> Vec<&'a Target> {
        let n = targets.len();
        (0..n).map(|i| &targets[(round + i) % n]).collect()
    }
}

/// What `redis-benchmark` replaces with a number under `-r`.
pub const RAND: &str = "__rand_int__";

/// A server to load.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// `edgefront rls --redis` from this binary.
    Edgefront(PathBuf),
    /// `redis-server` from this binary, with redis-cell from the module
    /// when one is given.
    Redis {
        server: PathBuf,
        cell: Option<PathBuf>,
    },
}

impl Target {
    /// How the report names it.
    pub fn name(&self) -> &'static str {
        match self {
            Target::Edgefront(_) => "edgefront",
            Target::Redis { cell: Some(_), .. } => "Redis + redis-cell",
            Target::Redis { cell: None, .. } => "Redis",
        }
    }

    /// Whether it answers `cmd`.
    pub fn answers(&self, cmd: &BenchCommand) -> bool {
        !cmd.cell || !matches!(self, Target::Redis { cell: None, .. })
    }
}

/// A running server, stopped when dropped.
struct Server {
    child: Child,
    addr: SocketAddr,
    _work: Option<WorkDir>,
}

/// A directory removed when dropped.
struct WorkDir(PathBuf);

impl Drop for WorkDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn pinned(bin: &Path, cpus: Option<&str>) -> Command {
    match cpus {
        Some(list) => {
            let mut c = Command::new("taskset");
            c.arg("-c").arg(list).arg(bin);
            c
        }
        None => Command::new(bin),
    }
}

/// A loopback port free a moment ago, for a server that cannot report the
/// one it bound.
fn free_port() -> Result<u16, String> {
    let l = TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    Ok(l.local_addr().map_err(|e| e.to_string())?.port())
}

impl Server {
    fn start(target: &Target, s: &Scenario) -> Result<Server, String> {
        let cpus = s.server_cpus.as_deref();
        match target {
            Target::Edgefront(bin) => {
                // The decision service needs a config tree; the Redis front
                // end has its own keys.
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let root = std::env::temp_dir()
                    .join(format!("edgefront-bench-resp-{}-{n}", std::process::id()));
                std::fs::create_dir_all(root.join("config"))
                    .map_err(|e| format!("{}: {e}", root.display()))?;
                let work = WorkDir(root);
                std::fs::write(
                    work.0.join("config/bench.yaml"),
                    "domain: bench\ndescriptors: []\n",
                )
                .map_err(|e| e.to_string())?;
                let mut child = pinned(bin, cpus)
                    .args(["rls", "--listen", "127.0.0.1:0", "--redis", "127.0.0.1:0"])
                    .env("RUNTIME_ROOT", &work.0)
                    .env("EDGEFRONT_LOG", "info")
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::inherit())
                    .spawn()
                    .map_err(|e| format!("{}: {e}", bin.display()))?;
                let stdout = child.stdout.take().ok_or("no stdout")?;
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    // Keeps reading after the start so the log never blocks.
                    for line in BufReader::new(stdout).lines() {
                        let Ok(line) = line else { break };
                        let _ = tx.send(line);
                    }
                });
                let mut server = Server {
                    child,
                    addr: SocketAddr::from(([127, 0, 0, 1], 0)),
                    _work: Some(work),
                };
                let deadline = Instant::now() + Duration::from_secs(10);
                loop {
                    let left = deadline.saturating_duration_since(Instant::now());
                    let line = rx
                        .recv_timeout(left)
                        .map_err(|_| "edgefront did not start listening".to_owned())?;
                    if let Some(addr) = listening(&line) {
                        server.addr = addr;
                        return Ok(server);
                    }
                }
            }
            Target::Redis { server, cell } => {
                let port = free_port()?;
                let mut cmd = pinned(server, cpus);
                cmd.args(["--bind", "127.0.0.1", "--port"])
                    .arg(port.to_string())
                    .args(["--save", "", "--appendonly", "no", "--daemonize", "no"])
                    .args(["--io-threads", &s.redis_io_threads.to_string()])
                    .args(["--io-threads-do-reads", "yes", "--loglevel", "warning"]);
                if let Some(m) = cell {
                    cmd.arg("--loadmodule").arg(m);
                }
                let child = cmd
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::inherit())
                    .spawn()
                    .map_err(|e| format!("{}: {e}", server.display()))?;
                let mut started = Server {
                    child,
                    addr: SocketAddr::from(([127, 0, 0, 1], port)),
                    _work: None,
                };
                let deadline = Instant::now() + Duration::from_secs(10);
                loop {
                    if let Ok(Some(status)) = started.child.try_wait() {
                        return Err(format!("{} exited: {status}", server.display()));
                    }
                    if matches!(ask(started.addr, &["PING".to_owned()]), Ok(a) if a == "+PONG") {
                        return Ok(started);
                    }
                    if Instant::now() > deadline {
                        return Err("redis-server did not start listening".into());
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        if !matches!(self.child.try_wait(), Ok(None)) {
            return;
        }
        let _ = Command::new("kill")
            .arg("-TERM")
            .arg(self.child.id().to_string())
            .status();
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end && matches!(self.child.try_wait(), Ok(None)) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The Redis front end's address in `edgefront rls`'s `listening` line.
fn listening(line: &str) -> Option<SocketAddr> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let fields = v.get("fields")?;
    if fields.get("message")?.as_str()? != "listening" {
        return None;
    }
    fields.get("redis")?.as_str()?.parse().ok()
}

/// `args` as one RESP multibulk request.
pub fn encode(args: &[String]) -> Vec<u8> {
    let mut out = format!("*{}\r\n", args.len()).into_bytes();
    for a in args {
        out.extend_from_slice(format!("${}\r\n", a.len()).as_bytes());
        out.extend_from_slice(a.as_bytes());
        out.extend_from_slice(b"\r\n");
    }
    out
}

/// Sends `args` on a fresh connection to `addr` and returns the answer's
/// first line, without its CRLF.
fn ask(addr: SocketAddr, args: &[String]) -> Result<String, String> {
    let mut s =
        TcpStream::connect_timeout(&addr, Duration::from_secs(2)).map_err(|e| e.to_string())?;
    s.set_read_timeout(Some(Duration::from_secs(5)))
        .map_err(|e| e.to_string())?;
    s.write_all(&encode(args)).map_err(|e| e.to_string())?;
    let mut got = Vec::new();
    let mut byte = [0u8; 1];
    while !got.ends_with(b"\r\n") {
        let n = s.read(&mut byte).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("the server closed the connection".into());
        }
        got.push(byte[0]);
    }
    got.truncate(got.len() - 2);
    Ok(String::from_utf8_lossy(&got).into_owned())
}

/// Checks that `addr` answers `cmd`, with its key's number fixed, with
/// something other than an error.
fn preflight(addr: SocketAddr, cmd: &BenchCommand) -> Result<(), String> {
    let args: Vec<String> = cmd
        .args
        .iter()
        .map(|a| a.replace(RAND, "000000000000"))
        .collect();
    let answer = ask(addr, &args)?;
    if answer.starts_with('-') {
        return Err(format!("{}: {answer}", cmd.name));
    }
    Ok(())
}

/// `redis-benchmark --csv`'s figures for one test.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Figures {
    pub rps: f64,
    pub avg_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
}

/// Reads `redis-benchmark --csv`'s output: a header naming the columns
/// and one row for the test.
pub fn parse_csv(text: &str) -> Result<Figures, String> {
    let fields = |l: &str| -> Vec<String> {
        l.split(',')
            .map(|f| f.trim().trim_matches('"').to_owned())
            .collect()
    };
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let header = lines
        .find(|l| l.starts_with("\"test\""))
        .ok_or_else(|| format!("no CSV header in {text:?}"))?;
    let names = fields(header);
    let row = lines.next().ok_or("no CSV row after the header")?;
    // The test's name is the command line, which may hold commas: the
    // figures are the last columns.
    let values = fields(row);
    if values.len() < names.len() {
        return Err(format!("a short CSV row: {row:?}"));
    }
    let offset = values.len() - names.len();
    let get = |name: &str| -> Result<f64, String> {
        let i = names
            .iter()
            .position(|n| n == name)
            .ok_or_else(|| format!("no {name} column"))?;
        values[i + offset]
            .parse()
            .map_err(|_| format!("{name}: {:?} is not a number", values[i + offset]))
    };
    let f = Figures {
        rps: get("rps")?,
        avg_ms: get("avg_latency_ms")?,
        p50_ms: get("p50_latency_ms")?,
        p95_ms: get("p95_latency_ms")?,
        p99_ms: get("p99_latency_ms")?,
        max_ms: get("max_latency_ms")?,
    };
    if f.rps.is_nan() || f.rps <= 0.0 {
        return Err(format!("no requests were answered: {row:?}"));
    }
    Ok(f)
}

/// One run of one command against one target.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Point {
    pub target: String,
    pub command: String,
    pub round: usize,
    /// `None` when the target does not answer the command.
    pub figures: Option<Figures>,
    /// Commands per second of the server's CPU time.
    pub per_cpu_second: Option<f64>,
    /// The server's peak resident memory after the run.
    pub peak_rss_kib: Option<u64>,
}

fn benchmark(
    s: &Scenario,
    bench: &Path,
    cmd: &BenchCommand,
    addr: SocketAddr,
    n: u64,
) -> Result<Figures, String> {
    let out = pinned(bench, s.client_cpus.as_deref())
        .args(s.benchmark_args(cmd, addr, n))
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("{}: {e}", bench.display()))?;
    if !out.status.success() {
        return Err(format!(
            "{} exited {}: {}",
            bench.display(),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    parse_csv(&String::from_utf8_lossy(&out.stdout))
}

/// Every command against one fresh `target`.
fn one(s: &Scenario, bench: &Path, target: &Target, round: usize) -> Result<Vec<Point>, String> {
    let server = Server::start(target, s)?;
    let pid = server.child.id();
    let mut points = Vec::new();
    for cmd in &s.commands {
        let mut p = Point {
            target: target.name().to_owned(),
            command: cmd.name.clone(),
            round,
            figures: None,
            per_cpu_second: None,
            peak_rss_kib: None,
        };
        if target.answers(cmd) {
            preflight(server.addr, cmd)?;
            if s.warmup_requests > 0 {
                benchmark(s, bench, cmd, server.addr, s.warmup_requests)?;
            }
            let before = cpu_secs(pid);
            let f = benchmark(s, bench, cmd, server.addr, s.requests)?;
            let after = cpu_secs(pid);
            p.per_cpu_second = match (before, after) {
                (Some(a), Some(b)) if b > a => Some(s.requests as f64 / (b - a)),
                _ => None,
            };
            p.peak_rss_kib = peak_rss_kib(pid);
            p.figures = Some(f);
        }
        points.push(p);
    }
    Ok(points)
}

/// Runs every target `runs` times with `redis-benchmark` at `bench`;
/// `progress` sees each run as it ends.
pub fn run(
    s: &Scenario,
    targets: &[Target],
    bench: &Path,
    mut progress: impl FnMut(&Point),
) -> Result<Report, String> {
    s.check()?;
    if targets.is_empty() {
        return Err("no target to run".into());
    }
    let mut points = Vec::new();
    for round in 0..s.runs {
        for t in s.round(targets, round) {
            for p in one(s, bench, t, round)? {
                progress(&p);
                points.push(p);
            }
        }
    }
    Ok(Report {
        scenario: s.name.clone(),
        clients: s.clients,
        pipeline: s.pipeline,
        threads: s.threads,
        requests: s.requests,
        summary: summarize(s, targets, &points),
        points,
    })
}

/// A target and command's medians over the rounds.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Summary {
    pub target: String,
    pub command: String,
    pub runs: usize,
    pub rps: f64,
    pub p50_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub per_cpu_second: Option<f64>,
    pub peak_rss_kib: Option<u64>,
}

/// Each target and command's medians, in the scenario's order; a command
/// a target does not answer has none.
pub fn summarize(s: &Scenario, targets: &[Target], points: &[Point]) -> Vec<Summary> {
    let mut out = Vec::new();
    for t in targets {
        for c in &s.commands {
            let runs: Vec<&Point> = points
                .iter()
                .filter(|p| p.target == t.name() && p.command == c.name)
                .collect();
            let figures: Vec<Figures> = runs.iter().filter_map(|p| p.figures).collect();
            if figures.is_empty() {
                continue;
            }
            let of = |f: fn(&Figures) -> f64| median(figures.iter().map(f).collect());
            let cpu: Vec<f64> = runs.iter().filter_map(|p| p.per_cpu_second).collect();
            let rss: Vec<u64> = runs.iter().filter_map(|p| p.peak_rss_kib).collect();
            out.push(Summary {
                target: t.name().to_owned(),
                command: c.name.clone(),
                runs: figures.len(),
                rps: of(|f| f.rps),
                p50_ms: of(|f| f.p50_ms),
                p99_ms: of(|f| f.p99_ms),
                max_ms: of(|f| f.max_ms),
                per_cpu_second: (!cpu.is_empty()).then(|| median(cpu)),
                peak_rss_kib: rss.iter().max().copied(),
            });
        }
    }
    out
}

/// A whole run: every point and the summary.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Report {
    pub scenario: String,
    pub clients: u32,
    pub pipeline: u32,
    pub threads: u32,
    pub requests: u64,
    pub summary: Vec<Summary>,
    pub points: Vec<Point>,
}

impl Report {
    /// The summary and every run, as Markdown tables.
    pub fn markdown(&self) -> String {
        let mut out = format!(
            "`{}`: {} requests a run from {} connections, {} pipelined on each, {} redis-benchmark threads.\n\n",
            self.scenario, self.requests, self.clients, self.pipeline, self.threads
        );
        out.push_str("| target | command | runs | commands/s | p50 ms | p99 ms | max ms | commands per CPU s | peak RSS MiB |\n");
        out.push_str("|---|---|---:|---:|---:|---:|---:|---:|---:|\n");
        for s in &self.summary {
            out.push_str(&format!(
                "| {} | {} | {} | {:.0} | {:.3} | {:.3} | {:.3} | {} | {} |\n",
                s.target,
                s.command,
                s.runs,
                s.rps,
                s.p50_ms,
                s.p99_ms,
                s.max_ms,
                s.per_cpu_second.map_or("-".into(), |v| format!("{v:.0}")),
                s.peak_rss_kib
                    .map_or("-".into(), |k| format!("{:.1}", k as f64 / 1024.0)),
            ));
        }
        out.push_str("\n| round | target | command | commands/s | p50 ms | p99 ms | max ms |\n");
        out.push_str("|---:|---|---|---:|---:|---:|---:|\n");
        for p in &self.points {
            match p.figures {
                Some(f) => out.push_str(&format!(
                    "| {} | {} | {} | {:.0} | {:.3} | {:.3} | {:.3} |\n",
                    p.round + 1,
                    p.target,
                    p.command,
                    f.rps,
                    f.p50_ms,
                    f.p99_ms,
                    f.max_ms
                )),
                None => out.push_str(&format!(
                    "| {} | {} | {} | not answered | | | |\n",
                    p.round + 1,
                    p.target,
                    p.command
                )),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests;
