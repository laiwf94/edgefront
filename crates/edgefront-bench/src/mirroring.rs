//! What request mirroring costs the primary: proxy week 8's last check.
//!
//! A route mirrored to a shadow cluster sends each sampled request twice:
//! once to its own cluster, whose answer the client gets, and once to the
//! shadow, whose answer is read and dropped. The mirror runs on its own
//! task with its own timeout, so a shadow that is slow or dead should
//! never hold up a primary; this measures how much it moves the primary's
//! tail anyway, from the CPU, sockets and memory the copies take.
//!
//! The scenario runs `edgefront proxy` (the binary given) in front of one
//! primary origin ([`Origin`], answering `GET /obj/<size>/<name>` at once)
//! and one shadow ([`Shadow`], which counts each copy as it arrives, then
//! answers 500 after `shadow_delay_ms`, longer than the mirror's timeout,
//! so every copy times out). Each mode is one configuration of the same
//! route: the first has no mirror (the baseline), the others mirror a
//! share of requests to the shadow. Everything else is the same: the
//! clusters, the endpoints, the open-loop schedule ([`crate::load`]) of
//! `rate` requests a second over `connections` HTTP/1.1 connections,
//! measured for `duration_s` after `warmup_s`.
//!
//! Every mode runs `runs` times, interleaved: round `r` runs the modes
//! in order starting at mode `r mod modes`, each on a fresh proxy, so
//! drift in the machine falls on every mode alike. Each run reports the
//! primary's response times (from each request's due time, so queueing
//! counts), the copies the shadow received per measured request, and the
//! proxy's CPU per request and peak resident memory where `/proc` shows
//! them. The summary gives each mirrored mode's p99 against the baseline
//! of the same round, as the median, lowest and highest of the rounds'
//! changes, and the change in the medians.

use std::io::{BufRead, BufReader};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use bytes::Bytes;
use http::{Response, StatusCode};
use http_body_util::Full;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use tokio::net::TcpListener;

use crate::load::{self, Get, LoadConfig, Protocol, Schedule};
use crate::origin::{Origin, object_size};

/// The scenario, as read from TOML.
#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Scenario {
    pub name: String,
    /// Requests a second, on a fixed schedule.
    pub rate: f64,
    /// HTTP/1.1 connections from the load generator to the proxy.
    pub connections: usize,
    pub warmup_s: f64,
    pub duration_s: f64,
    /// Runs of every mode.
    pub runs: usize,
    /// The size of the object every request asks for, in bytes.
    pub object_bytes: u64,
    /// How long the shadow holds each copy before answering 500.
    pub shadow_delay_ms: u64,
    /// The mirror's timeout.
    pub mirror_timeout_ms: u64,
    /// The mirror's `max_in_flight`.
    pub max_in_flight: u32,
    /// A `taskset -c` CPU list for the proxy, to keep it off the load
    /// generator's CPUs.
    #[serde(default)]
    pub proxy_cpus: Option<String>,
    /// The first mode is the baseline and must not mirror.
    pub modes: Vec<Mode>,
}

/// One configuration of the route.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Mode {
    pub name: String,
    /// The share of requests mirrored, in millionths; none is no mirror.
    #[serde(default)]
    pub sample_per_million: Option<u32>,
}

impl Scenario {
    /// Parses and checks a scenario.
    pub fn parse(text: &str) -> Result<Self, String> {
        let s: Scenario = toml::from_str(text).map_err(|e| e.to_string().trim_end().to_owned())?;
        s.check()?;
        Ok(s)
    }

    fn check(&self) -> Result<(), String> {
        let positive = |v: f64| v.is_finite() && v > 0.0;
        if !positive(self.rate) || !positive(self.duration_s) {
            return Err("rate and duration_s must be above zero".into());
        }
        if !(self.warmup_s.is_finite() && self.warmup_s >= 0.0) {
            return Err("warmup_s must be zero or more".into());
        }
        if self.connections == 0 || self.runs == 0 || self.max_in_flight == 0 {
            return Err("connections, runs and max_in_flight must be at least 1".into());
        }
        if self.mirror_timeout_ms == 0 {
            return Err("mirror_timeout_ms must be above zero".into());
        }
        if object_size(&self.path()).is_none() {
            return Err(format!(
                "object_bytes {} is over the origin's largest object",
                self.object_bytes
            ));
        }
        let Some(first) = self.modes.first() else {
            return Err("at least one mode is needed".into());
        };
        if first.sample_per_million.is_some() {
            return Err(format!(
                "the first mode, {:?}, is the baseline and must not mirror",
                first.name
            ));
        }
        for (i, m) in self.modes.iter().enumerate() {
            if m.name.is_empty() || self.modes[..i].iter().any(|o| o.name == m.name) {
                return Err(format!(
                    "mode names must be unique and not empty: {:?}",
                    m.name
                ));
            }
            if let Some(s) = m.sample_per_million
                && !(1..=1_000_000).contains(&s)
            {
                return Err(format!(
                    "mode {:?}: sample_per_million must be from 1 to 1000000",
                    m.name
                ));
            }
        }
        Ok(())
    }

    /// The path every request asks for.
    pub fn path(&self) -> String {
        format!("/obj/{}/mirrored", self.object_bytes)
    }

    /// The proxy's configuration for `mode`.
    pub fn proxy_config(&self, mode: &Mode, primary: SocketAddr, shadow: SocketAddr) -> String {
        let mirror = match mode.sample_per_million {
            Some(sample) => format!(
                r#","mirror":{{"cluster":"shadow","sample_per_million":{sample},"timeout":"{}ms","max_in_flight":{}}}"#,
                self.mirror_timeout_ms, self.max_in_flight
            ),
            None => String::new(),
        };
        format!(
            r#"{{"listen":"127.0.0.1:0","admin_listen":"127.0.0.1:0",
 "routes":[{{"path_prefix":"/obj/","cluster":"primary"{mirror}}}],
 "clusters":[{{"name":"primary","endpoints":[{{"address":"{primary}"}}]}},
             {{"name":"shadow","endpoints":[{{"address":"{shadow}"}}]}}]}}"#
        )
    }

    /// Which mode each run of round `round` uses, in order.
    pub fn round(&self, round: usize) -> Vec<&Mode> {
        let n = self.modes.len();
        (0..n).map(|i| &self.modes[(round + i) % n]).collect()
    }
}

/// One run's numbers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub mode: String,
    pub round: usize,
    pub scheduled: u64,
    pub completed: u64,
    /// Requests answered with anything but 2xx, or not answered.
    pub failed: u64,
    pub p50_us: f64,
    pub p99_us: f64,
    pub p999_us: f64,
    pub max_us: f64,
    /// Copies the shadow received during the measured phase, per measured
    /// request.
    pub copies_per_request: f64,
    /// The proxy's CPU time per measured request, where `/proc` shows it.
    pub cpu_us_per_request: Option<f64>,
    /// The proxy's peak resident memory, where `/proc` shows it.
    pub peak_rss_kib: Option<u64>,
}

/// A mirrored mode against the baseline.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub mode: String,
    pub median_p50_us: f64,
    pub median_p99_us: f64,
    pub median_p999_us: f64,
    pub median_cpu_us_per_request: Option<f64>,
    /// The rounds' p99 changes against the baseline of the same round, in
    /// percent: the median, lowest and highest. Zero for the baseline.
    pub p99_change_pct_median: f64,
    pub p99_change_pct_min: f64,
    pub p99_change_pct_max: f64,
    /// The median p99 against the baseline's median p99, in percent.
    pub median_p99_change_pct: f64,
    /// A distribution-free confidence interval for the median of the
    /// rounds' p99 changes, in percent: the order statistics that cover
    /// the median with at least 95% confidence ([`median_ci`]), and the
    /// confidence they reach. `None` with fewer than six rounds, too few
    /// to reach 95%.
    #[serde(default)]
    pub p99_change_pct_ci: Option<(f64, f64, f64)>,
    /// The median of the runs' copies per request.
    #[serde(default)]
    pub median_copies_per_request: f64,
}

/// Every run and the summary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub scenario: String,
    pub rate: f64,
    pub connections: usize,
    pub points: Vec<Point>,
    pub summary: Vec<Summary>,
}

/// The shadow: counts each request as it arrives, then answers 500 after
/// its delay.
pub struct Shadow {
    addr: SocketAddr,
    received: Arc<AtomicU64>,
    task: tokio::task::JoinHandle<()>,
}

impl Shadow {
    /// Binds a loopback port and serves until dropped.
    pub async fn bind(delay: Duration) -> std::io::Result<Shadow> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let addr = listener.local_addr()?;
        let received = Arc::new(AtomicU64::new(0));
        let counter = Arc::clone(&received);
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                    continue;
                };
                let _ = stream.set_nodelay(true);
                let counter = Arc::clone(&counter);
                tokio::spawn(async move {
                    let service = service_fn(move |_req| {
                        counter.fetch_add(1, Ordering::Relaxed);
                        async move {
                            tokio::time::sleep(delay).await;
                            let mut resp = Response::new(Full::new(Bytes::from_static(b"shadow")));
                            *resp.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
                            Ok::<_, std::convert::Infallible>(resp)
                        }
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        Ok(Shadow {
            addr,
            received,
            task,
        })
    }

    /// The bound address.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Requests received so far.
    pub fn received(&self) -> u64 {
        self.received.load(Ordering::Relaxed)
    }
}

impl Drop for Shadow {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// A running `edgefront proxy`, stopped when dropped.
struct Proxy {
    child: Child,
    addr: SocketAddr,
}

impl Proxy {
    fn start(bin: &Path, config: &Path, cpus: Option<&str>) -> Result<Proxy, String> {
        let mut cmd = match cpus {
            Some(list) => {
                let mut c = Command::new("taskset");
                c.arg("-c").arg(list).arg(bin);
                c
            }
            None => Command::new(bin),
        };
        let mut child = cmd
            .arg("proxy")
            .arg("--config")
            .arg(config)
            // The listening line only: no access log line per request.
            .env("EDGEFRONT_LOG", "warn,edgefront_core::reload=info")
            .env("EDGEFRONT_DRAIN_PERIOD", "0s")
            .env("EDGEFRONT_SHUTDOWN_TIMEOUT", "1s")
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
        let mut proxy = Proxy {
            child,
            addr: SocketAddr::from(([127, 0, 0, 1], 0)),
        };
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let line = rx
                .recv_timeout(left)
                .map_err(|_| "the proxy did not start listening".to_owned())?;
            if let Some(addr) = listening(&line) {
                proxy.addr = addr;
                return Ok(proxy);
            }
        }
    }

    fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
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

/// The proxy address in the `listening` log line.
fn listening(line: &str) -> Option<SocketAddr> {
    let v: serde_json::Value = serde_json::from_str(line).ok()?;
    let fields = v.get("fields")?;
    if fields.get("message")?.as_str()? != "listening" {
        return None;
    }
    fields.get("proxy")?.as_str()?.parse().ok()
}

/// A process's user and system CPU seconds, from `/proc`.
pub(crate) fn cpu_secs(pid: u32) -> Option<f64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = &stat[stat.rfind(')')? + 2..];
    let f: Vec<&str> = rest.split(' ').collect();
    let ticks = f.get(11)?.parse::<f64>().ok()? + f.get(12)?.parse::<f64>().ok()?;
    Some(ticks / 100.0)
}

/// A process's peak resident memory, from `/proc`.
pub(crate) fn peak_rss_kib(pid: u32) -> Option<u64> {
    let status = std::fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    status
        .lines()
        .find_map(|l| l.strip_prefix("VmHWM:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// One run of `mode` on a fresh proxy.
async fn one(
    s: &Scenario,
    mode: &Mode,
    round: usize,
    bin: &Path,
    work: &Path,
    origin: &Origin,
    shadow: &Arc<Shadow>,
) -> Result<Point, String> {
    let config = work.join(format!("{}-{round}.json", mode.name));
    std::fs::write(&config, s.proxy_config(mode, origin.addr(), shadow.addr()))
        .map_err(|e| format!("{}: {e}", config.display()))?;
    let proxy = Proxy::start(bin, &config, s.proxy_cpus.as_deref())?;
    let pid = proxy.pid();
    let mut cfg = LoadConfig::new(
        proxy.addr,
        Protocol::Http1,
        Schedule::constant(s.rate, Duration::from_secs_f64(s.duration_s))
            .with_warmup(s.rate, Duration::from_secs_f64(s.warmup_s)),
    );
    cfg.connections = s.connections;
    cfg.timeout = Duration::from_secs(5);
    // The CPU and the shadow's count when the measured phase starts.
    let marks = {
        let shadow = Arc::clone(shadow);
        let warmup = Duration::from_secs_f64(s.warmup_s);
        tokio::spawn(async move {
            tokio::time::sleep(warmup).await;
            (cpu_secs(pid), shadow.received())
        })
    };
    let report = load::run(cfg, Arc::new(Get(s.path())))
        .await
        .map_err(|e| e.to_string())?;
    let (cpu_start, copies_start) = marks.await.map_err(|e| e.to_string())?;
    let cpu_end = cpu_secs(pid);
    let copies = shadow.received().saturating_sub(copies_start);
    let rss = peak_rss_kib(pid);
    drop(proxy);
    let m = report.measured();
    let ok = m.status_classes[1];
    let us = |q: f64| m.response_time.value_at_quantile(q) as f64 / 1000.0;
    let scheduled = m.scheduled.max(1) as f64;
    Ok(Point {
        mode: mode.name.clone(),
        round,
        scheduled: m.scheduled,
        completed: m.completed,
        failed: m.scheduled - ok.min(m.scheduled),
        p50_us: us(0.5),
        p99_us: us(0.99),
        p999_us: us(0.999),
        max_us: m.response_time.max() as f64 / 1000.0,
        copies_per_request: copies as f64 / scheduled,
        cpu_us_per_request: match (cpu_start, cpu_end) {
            (Some(a), Some(b)) => Some((b - a) * 1e6 / scheduled),
            _ => None,
        },
        peak_rss_kib: rss,
    })
}

/// Runs every mode `runs` times against `edgefront proxy` at `bin`,
/// writing the proxies' configs under `work`; `progress` sees each run as
/// it ends.
pub fn run(
    s: &Scenario,
    bin: &Path,
    work: &Path,
    mut progress: impl FnMut(&Point),
) -> Result<Report, String> {
    s.check()?;
    std::fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let points = rt.block_on(async {
        let origin = Origin::bind(SocketAddr::from(([127, 0, 0, 1], 0)))
            .await
            .map_err(|e| e.to_string())?;
        let delay = Duration::from_millis(s.shadow_delay_ms);
        let shadow = Arc::new(Shadow::bind(delay).await.map_err(|e| e.to_string())?);
        let mut points = Vec::new();
        for round in 0..s.runs {
            for mode in s.round(round) {
                let p = one(s, mode, round, bin, work, &origin, &shadow).await?;
                progress(&p);
                points.push(p);
                // Let the shadow's held copies finish before the next run.
                tokio::time::sleep(delay.min(Duration::from_secs(2))).await;
            }
        }
        Ok::<_, String>(points)
    })?;
    Ok(Report {
        scenario: s.name.clone(),
        rate: s.rate,
        connections: s.connections,
        summary: summarize(s, &points),
        points,
    })
}

pub(crate) fn median(mut v: Vec<f64>) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

/// A distribution-free confidence interval for the median of `v`: the
/// order statistics `x(k)` and `x(n + 1 - k)` (sorted, from 1) with the
/// largest `k` whose coverage, `1 - 2 P(B < k)` for `B` binomial with `n`
/// trials of one half, is at least `level`. Returns the two bounds and the
/// coverage, or `None` when even the smallest and largest values cover
/// less than `level`. It assumes only that the rounds are independent
/// draws from one distribution, which suits changes as skewed as these.
pub fn median_ci(mut v: Vec<f64>, level: f64) -> Option<(f64, f64, f64)> {
    let n = v.len();
    if n == 0 {
        return None;
    }
    v.sort_by(f64::total_cmp);
    // P(B = i) for i = 0..n, built up from P(B = 0) = 2^-n.
    let mut pmf = Vec::with_capacity(n + 1);
    let mut p = 0.5f64.powi(n as i32);
    for i in 0..=n {
        pmf.push(p);
        p = p * (n - i) as f64 / (i + 1) as f64;
    }
    let mut best = None;
    let mut below = 0.0;
    for k in 1..=n.div_ceil(2) {
        // below = P(B < k) = P(B <= k - 1).
        below += pmf[k - 1];
        let coverage = 1.0 - 2.0 * below;
        if coverage < level {
            break;
        }
        best = Some((v[k - 1], v[n - k], coverage));
    }
    best
}

fn change_pct(value: f64, base: f64) -> f64 {
    if base > 0.0 {
        (value / base - 1.0) * 100.0
    } else {
        0.0
    }
}

/// Each mode's medians and its p99 against the baseline's.
pub fn summarize(s: &Scenario, points: &[Point]) -> Vec<Summary> {
    let base = &s.modes[0].name;
    let of = |mode: &str| -> Vec<&Point> { points.iter().filter(|p| p.mode == mode).collect() };
    let base_points = of(base);
    let base_p99 = median(base_points.iter().map(|p| p.p99_us).collect());
    s.modes
        .iter()
        .map(|mode| {
            let mine = of(&mode.name);
            let changes: Vec<f64> = mine
                .iter()
                .filter_map(|p| {
                    let b = base_points.iter().find(|b| b.round == p.round)?;
                    Some(change_pct(p.p99_us, b.p99_us))
                })
                .collect();
            let cpu: Vec<f64> = mine.iter().filter_map(|p| p.cpu_us_per_request).collect();
            let p99 = median(mine.iter().map(|p| p.p99_us).collect());
            Summary {
                mode: mode.name.clone(),
                median_p50_us: median(mine.iter().map(|p| p.p50_us).collect()),
                median_p99_us: p99,
                median_p999_us: median(mine.iter().map(|p| p.p999_us).collect()),
                median_cpu_us_per_request: (!cpu.is_empty()).then(|| median(cpu)),
                p99_change_pct_median: median(changes.clone()),
                p99_change_pct_min: changes.iter().copied().reduce(f64::min).unwrap_or(0.0),
                p99_change_pct_max: changes.iter().copied().reduce(f64::max).unwrap_or(0.0),
                median_p99_change_pct: change_pct(p99, base_p99),
                p99_change_pct_ci: median_ci(changes.clone(), 0.95),
                median_copies_per_request: median(
                    mine.iter().map(|p| p.copies_per_request).collect(),
                ),
            }
        })
        .collect()
}

impl Report {
    /// The runs, then the summary, as Markdown tables.
    pub fn markdown(&self) -> String {
        let opt = |v: Option<f64>, digits: usize| match v {
            Some(v) => format!("{v:.digits$}"),
            None => "-".into(),
        };
        let mut out = String::from(
            "| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |\n|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|\n",
        );
        for p in &self.points {
            out.push_str(&format!(
                "| {} | {} | {:.0} | {:.0} | {:.0} | {:.0} | {} | {} | {:.3} | {} | {} |\n",
                p.round + 1,
                p.mode,
                p.p50_us,
                p.p99_us,
                p.p999_us,
                p.max_us,
                p.completed,
                p.failed,
                p.copies_per_request,
                opt(p.cpu_us_per_request, 1),
                opt(p.peak_rss_kib.map(|k| k as f64 / 1024.0), 1),
            ));
        }
        out.push_str(
            "\n| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |\n|---|---:|---:|---:|---:|---:|---:|---:|---:|\n",
        );
        for s in &self.summary {
            let ci = match s.p99_change_pct_ci {
                Some((lo, hi, coverage)) => {
                    format!("{lo:+.2}% to {hi:+.2}% ({:.1}%)", coverage * 100.0)
                }
                None => "-".into(),
            };
            out.push_str(&format!(
                "| {} | {:.0} | {:.0} | {:.0} | {} | {:.3} | {:+.2}% ({:+.2}%, {:+.2}%) | {ci} | {:+.2}% |\n",
                s.mode,
                s.median_p50_us,
                s.median_p99_us,
                s.median_p999_us,
                opt(s.median_cpu_us_per_request, 1),
                s.median_copies_per_request,
                s.p99_change_pct_median,
                s.p99_change_pct_min,
                s.p99_change_pct_max,
                s.median_p99_change_pct,
            ));
        }
        out
    }
}

/// The default work directory for a run's configs.
pub fn work_dir() -> PathBuf {
    std::env::temp_dir().join(format!("edgefront-bench-mirroring-{}", std::process::id()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scenario() -> Scenario {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scenarios/mirroring.toml"
        ))
        .unwrap();
        Scenario::parse(&text).unwrap()
    }

    #[test]
    fn the_control_scenario_differs_only_in_its_shadow_and_length() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/scenarios/mirroring_fast_shadow.toml"
        ))
        .unwrap();
        let fast = Scenario::parse(&text).unwrap();
        let slow = scenario();
        assert_eq!(fast.shadow_delay_ms, 0);
        assert!(slow.shadow_delay_ms > slow.mirror_timeout_ms);
        assert_eq!(
            Scenario {
                name: slow.name.clone(),
                duration_s: slow.duration_s,
                runs: slow.runs,
                shadow_delay_ms: slow.shadow_delay_ms,
                modes: slow.modes.clone(),
                ..fast.clone()
            },
            slow
        );
        let samples = |s: &Scenario| {
            s.modes
                .iter()
                .map(|m| m.sample_per_million)
                .collect::<Vec<_>>()
        };
        assert_eq!(samples(&fast), samples(&slow));
    }

    #[test]
    fn the_scenario_parses_and_its_configs_validate() {
        let s = scenario();
        assert_eq!(s.modes[0].sample_per_million, None);
        assert!(s.modes.len() >= 2);
        let a: SocketAddr = "127.0.0.1:1".parse().unwrap();
        let b: SocketAddr = "127.0.0.1:2".parse().unwrap();
        for mode in &s.modes {
            let text = s.proxy_config(mode, a, b);
            let cfg = edgefront_core::config::Config::from_json(text.as_bytes())
                .unwrap_or_else(|e| panic!("{}: {e}\n{text}", mode.name));
            let route = &cfg.routes[0];
            assert_eq!(route.mirror.is_some(), mode.sample_per_million.is_some());
            assert_eq!(cfg.clusters.len(), 2);
        }
    }

    #[test]
    fn mistakes_are_refused() {
        let s = scenario();
        let bad = |f: &dyn Fn(&mut Scenario)| {
            let mut t = s.clone();
            f(&mut t);
            t.check().unwrap_err()
        };
        assert!(bad(&|t| t.rate = 0.0).contains("rate"));
        assert!(bad(&|t| t.duration_s = f64::NAN).contains("duration_s"));
        assert!(bad(&|t| t.warmup_s = -1.0).contains("warmup_s"));
        assert!(bad(&|t| t.connections = 0).contains("connections"));
        assert!(bad(&|t| t.runs = 0).contains("runs"));
        assert!(bad(&|t| t.max_in_flight = 0).contains("max_in_flight"));
        assert!(bad(&|t| t.mirror_timeout_ms = 0).contains("mirror_timeout_ms"));
        assert!(bad(&|t| t.object_bytes = u64::MAX).contains("object_bytes"));
        assert!(bad(&|t| t.modes.clear()).contains("at least one mode"));
        assert!(bad(&|t| t.modes.reverse()).contains("baseline"));
        assert!(bad(&|t| t.modes[1].name = t.modes[0].name.clone()).contains("unique"));
        assert!(bad(&|t| t.modes[1].name.clear()).contains("unique"));
        assert!(bad(&|t| t.modes[1].sample_per_million = Some(0)).contains("sample_per_million"));
        assert!(
            bad(&|t| t.modes[1].sample_per_million = Some(1_000_001))
                .contains("sample_per_million")
        );
        assert!(Scenario::parse("name = 1").is_err());
        assert!(Scenario::parse(&format!("{}\nextra = 1", "name = \"x\"")).is_err());
    }

    #[test]
    fn rounds_rotate_the_modes() {
        let mut s = scenario();
        s.modes = ["a", "b", "c"]
            .map(|n| Mode {
                name: n.into(),
                sample_per_million: None,
            })
            .to_vec();
        let names = |r| {
            s.round(r)
                .iter()
                .map(|m| m.name.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(0), ["a", "b", "c"]);
        assert_eq!(names(1), ["b", "c", "a"]);
        assert_eq!(names(3), ["a", "b", "c"]);
    }

    #[test]
    fn the_listening_line_names_the_proxy() {
        let line = r#"{"timestamp":"t","level":"INFO","fields":{"message":"listening","proxy":"127.0.0.1:4242","admin":"127.0.0.1:1"},"target":"edgefront_core::reload"}"#;
        assert_eq!(listening(line), Some("127.0.0.1:4242".parse().unwrap()));
        assert_eq!(listening(&line.replace("\"listening\"", "\"other\"")), None);
        assert_eq!(listening("not json"), None);
    }

    #[test]
    fn proc_reads_this_process() {
        let me = std::process::id();
        if Path::new("/proc/self/stat").exists() {
            assert!(cpu_secs(me).is_some());
            assert!(peak_rss_kib(me).unwrap() > 0);
        }
        assert_eq!(cpu_secs(u32::MAX), None);
        assert_eq!(peak_rss_kib(u32::MAX), None);
    }

    fn point(mode: &str, round: usize, p99: f64, cpu: Option<f64>) -> Point {
        Point {
            mode: mode.into(),
            round,
            p50_us: p99 / 2.0,
            p99_us: p99,
            p999_us: p99 * 2.0,
            cpu_us_per_request: cpu,
            peak_rss_kib: cpu.map(|_| 2048),
            ..Point::default()
        }
    }

    #[test]
    fn the_summary_pairs_each_round_with_its_baseline() {
        let mut s = scenario();
        s.modes.truncate(2);
        let off = s.modes[0].name.clone();
        let on = s.modes[1].name.clone();
        let points = vec![
            point(&off, 0, 100.0, Some(10.0)),
            point(&on, 0, 101.0, Some(12.0)),
            point(&off, 1, 200.0, Some(10.0)),
            point(&on, 1, 196.0, Some(12.0)),
            point(&off, 2, 150.0, None),
            point(&on, 2, 153.0, None),
        ];
        let sum = summarize(&s, &points);
        assert_eq!(sum[0].p99_change_pct_median, 0.0);
        assert_eq!(sum[0].median_p99_us, 150.0);
        let m = &sum[1];
        assert!((m.p99_change_pct_median - 1.0).abs() < 1e-9, "{m:?}");
        assert!((m.p99_change_pct_min + 2.0).abs() < 1e-9, "{m:?}");
        assert!((m.p99_change_pct_max - 2.0).abs() < 1e-9, "{m:?}");
        assert!((m.median_p99_change_pct - 2.0).abs() < 1e-9, "{m:?}");
        assert_eq!(m.median_cpu_us_per_request, Some(12.0));
        let report = Report {
            scenario: s.name.clone(),
            rate: s.rate,
            connections: s.connections,
            points,
            summary: sum,
        };
        let md = report.markdown();
        assert!(
            md.contains("| +1.00% (-2.00%, +2.00%) | - | +2.00% |"),
            "{md}"
        );
        assert!(md.contains("| 3 | "), "{md}");
        assert!(md.contains("| - | - |"), "{md}");
        // A mode with no runs, and medians of even counts.
        assert_eq!(median(vec![]), 0.0);
        assert_eq!(median(vec![1.0, 3.0]), 2.0);
        assert_eq!(change_pct(1.0, 0.0), 0.0);
        let lone = summarize(&s, &report.points[..1]);
        assert_eq!(lone[1].p99_change_pct_min, 0.0);
        assert_eq!(lone[1].median_cpu_us_per_request, None);
    }

    #[test]
    fn the_median_interval_takes_the_order_statistics_that_cover_it() {
        let v = |n: usize| (1..=n).rev().map(|i| i as f64).collect::<Vec<_>>();
        // Five values cover the median with 1 - 2/32 = 93.75% at most.
        assert_eq!(median_ci(v(5), 0.95), None);
        assert_eq!(median_ci(v(5), 0.9), Some((1.0, 5.0, 0.9375)));
        // Six: the extremes, at 1 - 2/64.
        assert_eq!(median_ci(v(6), 0.95), Some((1.0, 6.0, 0.96875)));
        // Twenty: x(6) and x(15), at 95.86%, the textbook pair.
        let (lo, hi, c) = median_ci(v(20), 0.95).unwrap();
        assert_eq!((lo, hi), (6.0, 15.0));
        assert!((c - 0.958_610_5).abs() < 1e-6, "{c}");
        // Thirty: x(10) and x(21), at 95.72%.
        let (lo, hi, c) = median_ci(v(30), 0.95).unwrap();
        assert_eq!((lo, hi), (10.0, 21.0));
        assert!((c - 0.957_226_1).abs() < 1e-6, "{c}");
        assert_eq!(median_ci(Vec::new(), 0.95), None);
        assert_eq!(median_ci(vec![3.0], 0.5), None);
        assert_eq!(median_ci(vec![3.0], 0.0), Some((3.0, 3.0, 0.0)));
    }

    #[test]
    fn a_missing_binary_fails_the_run() {
        let mut s = scenario();
        s.runs = 1;
        let work = work_dir().join("missing");
        let err = run(&s, Path::new("/nonexistent/edgefront"), &work, |_| {}).unwrap_err();
        assert!(err.contains("/nonexistent/edgefront"), "{err}");
        let _ = std::fs::remove_dir_all(&work);
        s.runs = 0;
        assert!(run(&s, Path::new("x"), &work, |_| {}).is_err());
    }
}
