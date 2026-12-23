//! Disk health: error counters per disk, exclusion after a threshold, the
//! metrics families and the admin view of the disks.
//!
//! [`Health`] keeps one [`DiskHealth`] per disk of a
//! [`DiskSet`](super::DiskSet) and a bit mask of the disks that take
//! traffic. The set reports every I/O error a disk returns with
//! [`Health::record_error`]: a read, a write or its sync, a tombstone, a
//! compaction or opening the store. When a disk has returned
//! [`HealthPolicy::max_errors`] errors within one
//! [`HealthPolicy::window`], its bit is cleared and the set stops using
//! it: reads of the objects on it are misses, new objects are placed
//! among the remaining disks (each goes where it would in a set without
//! the disk, so nothing else moves) and removals no longer wait on it.
//!
//! The window is fixed, not sliding: it opens at the first error after
//! the last one closed, and a disk that returns fewer errors than the
//! threshold within it starts again from zero. Successes do not reset the
//! count, so a disk that fails one request in ten under load is still
//! excluded quickly: at the default five errors in ten seconds, a disk
//! that fails every read is out after its fifth failed read, well within
//! a second under any real load.
//!
//! An excluded disk stays out until an operator includes it again
//! ([`super::DiskSet::include`]), which empties it first: while it was
//! out, objects it held may have been replaced on other disks or purged
//! without it hearing, and serving them again would be stale. The set
//! also writes a marker file ([`EXCLUDED_MARKER`]) into an excluded disk's
//! directory where it still can, so a restart keeps it out too.
//!
//! The hot path reads one atomic, the eligible mask. The error path takes
//! the disk's own small lock, once per error.

use std::fmt::Write as _;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use edgefront_core::metrics::{Kind, family, gauge};
use serde::Serialize;

/// The file an excluded disk's directory holds, with the reason inside,
/// while the disk is excluded.
pub const EXCLUDED_MARKER: &str = "EXCLUDED";

/// When a disk is excluded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HealthPolicy {
    /// Errors within one window that exclude a disk; at least 1.
    pub max_errors: u32,
    /// The window the errors are counted over.
    pub window: Duration,
}

impl Default for HealthPolicy {
    fn default() -> Self {
        HealthPolicy {
            max_errors: 5,
            window: Duration::from_secs(10),
        }
    }
}

/// The operation an I/O error came from, a label of the error counter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Read,
    Write,
    Remove,
    Compact,
    Open,
}

impl Op {
    /// Every operation, in the order the counters list them.
    pub const ALL: [Op; 5] = [Op::Read, Op::Write, Op::Remove, Op::Compact, Op::Open];

    pub fn as_str(self) -> &'static str {
        match self {
            Op::Read => "read",
            Op::Write => "write",
            Op::Remove => "remove",
            Op::Compact => "compact",
            Op::Open => "open",
        }
    }

    fn index(self) -> usize {
        self as usize
    }
}

/// What one disk's health tracks beyond its atomics.
#[derive(Debug, Default)]
struct Window {
    /// When the current window opened, if one is open.
    opened: Option<Instant>,
    /// Errors in it.
    count: u32,
    /// When the disk was last excluded, while it is.
    excluded_at: Option<Instant>,
    /// Why it was excluded, while it is.
    reason: Option<String>,
    /// The last error the disk returned.
    last_error: Option<String>,
}

/// One disk's error counters and exclusion state.
#[derive(Debug, Default)]
pub struct DiskHealth {
    errors: [AtomicU64; Op::ALL.len()],
    exclusions: AtomicU64,
    inclusions: AtomicU64,
    window: Mutex<Window>,
}

impl DiskHealth {
    /// I/O errors from `op` since the start.
    pub fn errors(&self, op: Op) -> u64 {
        self.errors[op.index()].load(Ordering::Relaxed)
    }

    /// I/O errors from every operation since the start.
    pub fn errors_total(&self) -> u64 {
        self.errors.iter().map(|e| e.load(Ordering::Relaxed)).sum()
    }

    /// Times the disk was excluded.
    pub fn exclusions(&self) -> u64 {
        self.exclusions.load(Ordering::Relaxed)
    }

    /// Times the disk was included again.
    pub fn inclusions(&self) -> u64 {
        self.inclusions.load(Ordering::Relaxed)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Window> {
        self.window.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The health of every disk of a set and the mask of those in use.
#[derive(Debug)]
pub struct Health {
    policy: HealthPolicy,
    disks: Vec<DiskHealth>,
    /// Bit `i` is set while disk `i` takes traffic.
    eligible: AtomicU64,
}

/// One disk as the admin API and the logs show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiskStatus {
    /// Its position in the configuration, which admin commands name.
    pub disk: usize,
    pub path: String,
    /// `"ok"` or `"excluded"`.
    pub state: &'static str,
    /// Why it is excluded, while it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// Whole seconds it has been excluded, while it is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excluded_secs: Option<u64>,
    pub errors: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    pub exclusions: u64,
    pub objects: u64,
    pub bytes: u64,
    pub capacity: u64,
}

fn bit(d: usize) -> u64 {
    1u64 << d
}

impl Health {
    /// Health for `disks` disks, all in use. At most 64.
    pub fn new(disks: usize, policy: HealthPolicy) -> Self {
        assert!(disks <= 64, "at most 64 disks");
        let policy = HealthPolicy {
            max_errors: policy.max_errors.max(1),
            ..policy
        };
        Health {
            policy,
            disks: (0..disks).map(|_| DiskHealth::default()).collect(),
            eligible: AtomicU64::new(if disks == 64 {
                u64::MAX
            } else {
                bit(disks) - 1
            }),
        }
    }

    /// The policy in force.
    pub fn policy(&self) -> HealthPolicy {
        self.policy
    }

    /// The mask of disks in use: bit `i` for disk `i`.
    pub fn eligible(&self) -> u64 {
        self.eligible.load(Ordering::Acquire)
    }

    /// Whether disk `d` is in use.
    pub fn is_eligible(&self, d: usize) -> bool {
        self.eligible() & bit(d) != 0
    }

    /// Disk `d`'s counters.
    pub fn disk(&self, d: usize) -> &DiskHealth {
        &self.disks[d]
    }

    /// Counts an I/O error of disk `d` at `now`. Returns true if this
    /// error excluded the disk; the caller then stops using it
    /// ([`super::DiskSet`] forgets its objects). An error from a disk
    /// already excluded is counted and changes nothing.
    pub fn record_error(
        &self,
        d: usize,
        op: Op,
        error: &dyn std::fmt::Display,
        now: Instant,
    ) -> bool {
        let disk = &self.disks[d];
        disk.errors[op.index()].fetch_add(1, Ordering::Relaxed);
        let mut w = disk.lock();
        w.last_error = Some(format!("{}: {error}", op.as_str()));
        if !self.is_eligible(d) {
            return false;
        }
        match w.opened {
            Some(opened) if now.saturating_duration_since(opened) < self.policy.window => {
                w.count += 1;
            }
            _ => {
                w.opened = Some(now);
                w.count = 1;
            }
        }
        if w.count < self.policy.max_errors {
            return false;
        }
        let reason = format!(
            "{} I/O errors within {:?}, the last on {}: {error}",
            w.count,
            self.policy.window,
            op.as_str()
        );
        self.exclude_locked(d, &mut w, reason, now)
    }

    /// Takes disk `d` out of use for `reason`, as an operator or a failed
    /// start does. Returns false if it was already out.
    pub fn exclude(&self, d: usize, reason: String, now: Instant) -> bool {
        let disk = &self.disks[d];
        let mut w = disk.lock();
        self.exclude_locked(d, &mut w, reason, now)
    }

    fn exclude_locked(&self, d: usize, w: &mut Window, reason: String, now: Instant) -> bool {
        // The window lock orders exclusions and inclusions of one disk.
        let before = self.eligible.fetch_and(!bit(d), Ordering::AcqRel);
        if before & bit(d) == 0 {
            return false;
        }
        w.opened = None;
        w.count = 0;
        w.excluded_at = Some(now);
        w.reason = Some(reason);
        self.disks[d].exclusions.fetch_add(1, Ordering::Relaxed);
        true
    }

    /// Puts disk `d` back in use with a fresh error window. Returns false
    /// if it was in use already.
    pub fn include(&self, d: usize) -> bool {
        let disk = &self.disks[d];
        let mut w = disk.lock();
        let before = self.eligible.fetch_or(bit(d), Ordering::AcqRel);
        if before & bit(d) != 0 {
            return false;
        }
        w.opened = None;
        w.count = 0;
        w.excluded_at = None;
        w.reason = None;
        disk.inclusions.fetch_add(1, Ordering::Relaxed);
        true
    }

    /// Why disk `d` is excluded, while it is.
    pub fn reason(&self, d: usize) -> Option<String> {
        self.disks[d].lock().reason.clone()
    }

    /// Disk `d`'s status, without the store's numbers, which the caller
    /// fills in.
    pub fn status(&self, d: usize, path: &Path, now: Instant) -> DiskStatus {
        let disk = &self.disks[d];
        let w = disk.lock();
        let excluded = !self.is_eligible(d);
        DiskStatus {
            disk: d,
            path: path.display().to_string(),
            state: if excluded { "excluded" } else { "ok" },
            reason: if excluded { w.reason.clone() } else { None },
            excluded_secs: w
                .excluded_at
                .filter(|_| excluded)
                .map(|at| now.saturating_duration_since(at).as_secs()),
            errors: disk.errors_total(),
            last_error: w.last_error.clone(),
            exclusions: disk.exclusions(),
            objects: 0,
            bytes: 0,
            capacity: 0,
        }
    }

    /// Writes the health families, each name starting `<prefix>_disk`,
    /// with each disk labelled by its position and path. `stores` gives
    /// each disk's objects, live bytes and capacity, or `None` for a disk
    /// whose store is not open.
    pub fn render(
        &self,
        out: &mut String,
        prefix: &str,
        paths: &[&Path],
        stores: &[Option<(u64, u64, u64)>],
    ) {
        let labels: Vec<String> = paths
            .iter()
            .enumerate()
            .map(|(d, p)| {
                format!(
                    "disk=\"{d}\",path=\"{}\"",
                    escape_label(&p.display().to_string())
                )
            })
            .collect();
        gauge(
            out,
            &format!("{prefix}_disks_eligible"),
            "Disks of the disk tier in use.",
            u64::from(self.eligible().count_ones()),
        );
        let name = format!("{prefix}_disk_excluded");
        family(
            out,
            &name,
            "Whether a disk is excluded after I/O errors or by an operator (1) or in use (0).",
            Kind::Gauge,
        );
        for (d, l) in labels.iter().enumerate() {
            let _ = writeln!(out, "{name}{{{l}}} {}", u8::from(!self.is_eligible(d)));
        }
        let name = format!("{prefix}_disk_errors_total");
        family(
            out,
            &name,
            "I/O errors a disk returned, by operation.",
            Kind::Counter,
        );
        for (d, l) in labels.iter().enumerate() {
            for op in Op::ALL {
                let _ = writeln!(
                    out,
                    "{name}{{{l},op=\"{}\"}} {}",
                    op.as_str(),
                    self.disks[d].errors(op)
                );
            }
        }
        for (suffix, help, read) in [
            (
                "exclusions_total",
                "Times a disk was excluded.",
                DiskHealth::exclusions as fn(&DiskHealth) -> u64,
            ),
            (
                "inclusions_total",
                "Times an excluded disk was included again.",
                DiskHealth::inclusions,
            ),
        ] {
            let name = format!("{prefix}_disk_{suffix}");
            family(out, &name, help, Kind::Counter);
            for (d, l) in labels.iter().enumerate() {
                let _ = writeln!(out, "{name}{{{l}}} {}", read(&self.disks[d]));
            }
        }
        for (i, (suffix, help)) in [
            ("store_objects", "Objects a disk holds."),
            ("store_bytes", "Bytes of live records on a disk."),
            (
                "store_capacity_bytes",
                "The capacity a disk's segments are held to.",
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let name = format!("{prefix}_disk_{suffix}");
            family(out, &name, help, Kind::Gauge);
            for (l, store) in labels.iter().zip(stores) {
                let v = store.map_or(0, |(objects, bytes, capacity)| {
                    [objects, bytes, capacity][i]
                });
                let _ = writeln!(out, "{name}{{{l}}} {v}");
            }
        }
    }
}

/// Escapes a label value for the text exposition format.
pub(super) fn escape_label(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    for c in v.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out
}

/// An admin command's choice of disk: its position or its configured path.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DiskRef {
    #[serde(default)]
    pub disk: Option<usize>,
    #[serde(default)]
    pub path: Option<String>,
}

impl DiskRef {
    /// Parses a `{"disk": 2}` or `{"path": "/mnt/nvme2/cache"}` body.
    pub fn parse(body: &[u8]) -> Result<Self, String> {
        let r: DiskRef =
            serde_json::from_slice(body).map_err(|e| format!("invalid disk request: {e}"))?;
        match (&r.disk, &r.path) {
            (Some(_), Some(_)) => Err("name the disk by \"disk\" or by \"path\", not both".into()),
            (None, None) => Err("name the disk by \"disk\" (its position) or \"path\"".into()),
            _ => Ok(r),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err() -> std::io::Error {
        std::io::Error::other("injected")
    }

    #[test]
    fn excludes_after_the_threshold_within_a_window() {
        let h = Health::new(3, HealthPolicy::default());
        assert_eq!(h.eligible(), 0b111);
        let t0 = Instant::now();
        for i in 0..4 {
            assert!(!h.record_error(1, Op::Read, &err(), t0 + Duration::from_millis(i)));
        }
        assert!(h.is_eligible(1));
        assert!(h.record_error(1, Op::Write, &err(), t0 + Duration::from_millis(5)));
        assert_eq!(h.eligible(), 0b101);
        assert!(!h.is_eligible(1));
        assert_eq!(h.disk(1).exclusions(), 1);
        assert_eq!(h.disk(1).errors(Op::Read), 4);
        assert_eq!(h.disk(1).errors(Op::Write), 1);
        let reason = h.reason(1).unwrap();
        assert!(
            reason.starts_with("5 I/O errors within 10s, the last on write"),
            "{reason}"
        );
        // More errors from an excluded disk are counted and change nothing.
        assert!(!h.record_error(1, Op::Read, &err(), t0 + Duration::from_millis(6)));
        assert_eq!(h.disk(1).errors_total(), 6);
        assert_eq!(h.disk(1).exclusions(), 1);
        // The others are untouched.
        assert_eq!(h.disk(0).errors_total(), 0);
        assert!(h.reason(0).is_none());
    }

    #[test]
    fn errors_spread_over_windows_do_not_exclude() {
        let h = Health::new(
            2,
            HealthPolicy {
                max_errors: 3,
                window: Duration::from_secs(1),
            },
        );
        let t0 = Instant::now();
        // Two errors a window, for many windows.
        for w in 0..20u64 {
            let at = t0 + Duration::from_millis(w * 1_000);
            assert!(!h.record_error(0, Op::Read, &err(), at));
            assert!(!h.record_error(0, Op::Read, &err(), at + Duration::from_millis(999)));
        }
        assert!(h.is_eligible(0));
        assert_eq!(h.disk(0).errors(Op::Read), 40);
        // Three in one window do.
        let at = t0 + Duration::from_secs(100);
        h.record_error(0, Op::Read, &err(), at);
        h.record_error(0, Op::Read, &err(), at);
        assert!(h.record_error(0, Op::Read, &err(), at));
    }

    #[test]
    fn include_restores_the_disk_with_a_fresh_window() {
        let h = Health::new(
            2,
            HealthPolicy {
                max_errors: 2,
                window: Duration::from_secs(60),
            },
        );
        let t0 = Instant::now();
        assert!(!h.include(0));
        h.record_error(0, Op::Read, &err(), t0);
        assert!(h.record_error(0, Op::Read, &err(), t0));
        assert!(h.include(0));
        assert!(!h.include(0));
        assert!(h.is_eligible(0));
        assert_eq!(h.disk(0).inclusions(), 1);
        assert!(h.reason(0).is_none());
        // The count starts again: one error does not exclude.
        assert!(!h.record_error(0, Op::Read, &err(), t0 + Duration::from_secs(1)));
        assert!(h.is_eligible(0));
    }

    #[test]
    fn exclude_by_hand_and_the_status() {
        let h = Health::new(2, HealthPolicy::default());
        let t0 = Instant::now();
        let path = Path::new("/mnt/a");
        assert!(h.exclude(1, "maintenance".into(), t0));
        assert!(!h.exclude(1, "again".into(), t0));
        let s = h.status(1, path, t0 + Duration::from_secs(3));
        assert_eq!(s.state, "excluded");
        assert_eq!(s.reason.as_deref(), Some("maintenance"));
        assert_eq!(s.excluded_secs, Some(3));
        assert_eq!(s.path, "/mnt/a");
        let ok = h.status(0, path, t0);
        assert_eq!(ok.state, "ok");
        assert_eq!(ok.reason, None);
        assert_eq!(ok.excluded_secs, None);
        let json = serde_json::to_value(&ok).unwrap();
        assert_eq!(json["state"], "ok");
        assert!(json.get("reason").is_none());
        assert_eq!(json["disk"], 0);
    }

    #[test]
    fn a_zero_threshold_is_one() {
        let h = Health::new(
            1,
            HealthPolicy {
                max_errors: 0,
                window: Duration::from_secs(1),
            },
        );
        assert_eq!(h.policy().max_errors, 1);
        assert!(h.record_error(0, Op::Open, &err(), Instant::now()));
        assert_eq!(h.eligible(), 0);
    }

    #[test]
    fn sixty_four_disks_fill_the_mask() {
        let h = Health::new(64, HealthPolicy::default());
        assert_eq!(h.eligible(), u64::MAX);
        assert!(h.exclude(63, "x".into(), Instant::now()));
        assert_eq!(h.eligible(), u64::MAX >> 1);
    }

    #[test]
    fn renders_every_family_and_escapes_paths() {
        let h = Health::new(2, HealthPolicy::default());
        let t0 = Instant::now();
        h.record_error(1, Op::Compact, &err(), t0);
        h.exclude(1, "x".into(), t0);
        let paths = [Path::new("/mnt/a"), Path::new("/mnt/\"b\"\\\n")];
        let mut out = String::new();
        h.render(&mut out, "cachet", &paths, &[Some((3, 300, 1000)), None]);
        let b = "disk=\"1\",path=\"/mnt/\\\"b\\\"\\\\\\n\"";
        for line in [
            "cachet_disks_eligible 1".to_string(),
            "cachet_disk_excluded{disk=\"0\",path=\"/mnt/a\"} 0".into(),
            format!("cachet_disk_excluded{{{b}}} 1"),
            format!("cachet_disk_errors_total{{{b},op=\"compact\"}} 1"),
            format!("cachet_disk_errors_total{{{b},op=\"read\"}} 0"),
            format!("cachet_disk_exclusions_total{{{b}}} 1"),
            "cachet_disk_inclusions_total{disk=\"0\",path=\"/mnt/a\"} 0".into(),
            "cachet_disk_store_objects{disk=\"0\",path=\"/mnt/a\"} 3".into(),
            "cachet_disk_store_bytes{disk=\"0\",path=\"/mnt/a\"} 300".into(),
            "cachet_disk_store_capacity_bytes{disk=\"0\",path=\"/mnt/a\"} 1000".into(),
            format!("cachet_disk_store_objects{{{b}}} 0"),
        ] {
            assert!(out.lines().any(|l| l == line), "missing {line} in\n{out}");
        }
        // Every sample line is `name{labels} value` or `name value`, and
        // every family is typed once.
        let mut types = 0;
        for line in out.lines() {
            if line.starts_with("# TYPE ") {
                types += 1;
                continue;
            }
            if line.starts_with('#') {
                continue;
            }
            let value = line.rsplit(' ').next().unwrap();
            assert!(value.parse::<u64>().is_ok(), "{line}");
            assert!(line.starts_with("cachet_disk"), "{line}");
        }
        assert_eq!(types, 8);
        assert_eq!(out.lines().filter(|l| l.contains("op=")).count(), 10);
    }

    #[test]
    fn parses_disk_references() {
        assert_eq!(
            DiskRef::parse(br#"{"disk": 2}"#).unwrap(),
            DiskRef {
                disk: Some(2),
                path: None
            }
        );
        assert_eq!(
            DiskRef::parse(br#"{"path": "/mnt/b"}"#)
                .unwrap()
                .path
                .as_deref(),
            Some("/mnt/b")
        );
        for bad in [
            &br#"{}"#[..],
            br#"{"disk": 1, "path": "/x"}"#,
            br#"{"disk": -1}"#,
            br#"{"disk": 1, "other": 2}"#,
            b"not json",
        ] {
            assert!(
                DiskRef::parse(bad).is_err(),
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
    }

    #[test]
    fn op_labels() {
        let names: Vec<&str> = Op::ALL.iter().map(|o| o.as_str()).collect();
        assert_eq!(names, ["read", "write", "remove", "compact", "open"]);
    }
}
