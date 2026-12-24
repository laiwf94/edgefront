//! Rebalance: moving objects to the disk placement names for them, in the
//! background, under a byte rate cap.
//!
//! An object stays where it was written until it is written again, so
//! after a disk is added (or an excluded one is included again, empty) the
//! keys that placement now gives the new disk are still on the old ones,
//! and the new disk fills only with new objects. A [`Rebalancer`] finds
//! those keys and moves each to its placed disk. With weighted rendezvous
//! placement ([`super::place`]) they are the new disk's share of the
//! weight, 1/N of the objects with N equal disks, and every one of them
//! moves to the new disk: nothing moves between the disks that were
//! there before.
//!
//! **One move** ([`DiskSet::relocate`]) reads the record from the disk
//! that holds it, writes it to the placed disk and syncs it, switches the
//! front to the placed disk, and only then removes the old copy, with a
//! tombstone. A read finds the object on one disk or the other at every
//! step: one that looked the key up before the switch and reads the old
//! disk after the removal sees the front name the new disk and reads it
//! there ([`super::io`] passes the read to that disk's queue). A crash
//! between the write and the removal leaves the key on both disks, and
//! the next start keeps the copy on its placed disk.
//!
//! The switch happens only if nothing changed the key meanwhile: the
//! front still names the old disk, both disks are still in use, and no
//! disk was excluded or included during the move. Otherwise the new copy
//! is dropped and the move is skipped, so a purge or a newer write during
//! a move is never undone by it; the worst case is a miss. In a node the
//! moves run on the placed disk's writer thread ([`super::io`]), the same
//! thread every write of those keys goes through, so a move and a write
//! of the same key never overlap.
//!
//! **Pacing.** Each move's bytes are paid for in time at the configured
//! rate before the next move starts, so a rebalance never takes more than
//! that rate of the disks' bandwidth however fast they are; requests keep
//! the rest. Writes queued by requests go first: a move waits for room in
//! the placed disk's write queue and is queued behind what is there.
//!
//! **Progress.** A pass counts the keys and bytes to move when it starts,
//! then reports what it moved, skipped and failed as it goes
//! ([`Rebalancer::progress`], [`Rebalancer::render_metrics`]); the admin
//! API shows it under `GET /disks`.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use edgefront_core::metrics::{Kind, family};
use serde::Serialize;

use super::health::Op;
use super::io::IoQueues;
use super::{DiskSet, FRONT_SHARDS};
use crate::object::Key;

/// The default cap on the bytes a rebalance moves per second.
pub const DEFAULT_RATE: u64 = 64 << 20;

/// How long a move waits before asking again for room in a full write
/// queue.
const QUEUE_RETRY: Duration = Duration::from_millis(5);

/// How often a pass waiting for a queued move checks whether it was
/// stopped.
const STOP_POLL: Duration = Duration::from_millis(50);

/// One key to move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub key: Key,
    /// The disk that holds it.
    pub from: usize,
    /// The disk placement names for it.
    pub to: usize,
}

/// What a pass has to move, counted when it starts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Plan {
    pub keys: u64,
    /// The keys' records on disk, headers included.
    pub bytes: u64,
}

/// What one [`DiskSet::relocate`] came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Relocation {
    /// The key is on its placed disk now; `bytes` were written there.
    Moved { bytes: u64 },
    /// Nothing to move any more: the key is gone, was written again or
    /// moved, a disk went out of use, or the record was too large for the
    /// placed disk. Nothing was lost.
    Skipped,
    /// A disk failed to read or write it; the error was counted against
    /// the disk ([`super::health`]). The key stays where it was, unless
    /// its record could not be read, which is a miss as on any read.
    Failed,
}

impl DiskSet {
    /// The keys of front shard `shard` held on a disk in use other than
    /// the one placement names among the disks in `eligible`. The shard is
    /// copied under its lock and placed outside it, so readers of its
    /// keys wait only for the copy.
    pub fn misplaced_in(&self, shard: usize, eligible: u64) -> Vec<Move> {
        let entries: Vec<(Key, u8)> = self.front[shard]
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(k, &d)| (k.clone(), d))
            .collect();
        entries
            .into_iter()
            .filter_map(|(key, from)| {
                let from = usize::from(from);
                if eligible & (1 << from) == 0 {
                    return None;
                }
                let to = self.place_among(&key, eligible)?;
                (to != from).then_some(Move { key, from, to })
            })
            .collect()
    }

    /// Every key held off its placed disk among the disks in `eligible`,
    /// and the bytes of their records.
    pub fn plan(&self, eligible: u64) -> Plan {
        let mut plan = Plan::default();
        for shard in 0..FRONT_SHARDS {
            for m in self.misplaced_in(shard, eligible) {
                plan.keys += 1;
                plan.bytes += self.disks[m.from]
                    .store()
                    .as_ref()
                    .and_then(|s| s.frame_len(&m.key))
                    .unwrap_or(0);
            }
        }
        plan
    }

    /// Moves `key` from disk `from`, where the front has it, to disk `to`,
    /// where placement among the disks in use puts it: copy, switch the
    /// front, remove the old copy. Skipped if that no longer describes the
    /// key, or if anything changed it during the move (see the module
    /// documentation). Blocks on both disks.
    pub fn relocate(&self, key: &Key, from: usize, to: usize) -> Relocation {
        let n = self.disks.len();
        if from == to || from >= n || to >= n {
            return Relocation::Skipped;
        }
        let both = (1u64 << from) | (1u64 << to);
        let generation = self.generation.load(Ordering::Acquire);
        let eligible = self.health.eligible();
        if eligible & both != both
            || self.disk_of(key) != Some(from)
            || self.place_among(key, eligible) != Some(to)
        {
            return Relocation::Skipped;
        }
        let src_guard = self.disks[from].store();
        let dst_guard = self.disks[to].store();
        let (Some(src), Some(dst)) = (src_guard.as_ref(), dst_guard.as_ref()) else {
            return Relocation::Skipped;
        };
        let entry = match src.try_get(key) {
            Ok(Some(entry)) => entry,
            Ok(None) => {
                // Gone or damaged: forgotten as a read would.
                self.sync_dropped(from, src);
                let mut shard = self.shard(key);
                if shard.get(key) == Some(&(from as u8)) && !src.contains(key) {
                    shard.remove(key);
                }
                return Relocation::Skipped;
            }
            Err(e) => {
                drop((src_guard, dst_guard));
                self.note_error(from, Op::Read, &e);
                return Relocation::Failed;
            }
        };
        match dst.put(key, &entry) {
            Ok(true) => {}
            Ok(false) => return Relocation::Skipped,
            Err(e) => {
                // The record may be indexed though its sync failed; the
                // front does not name it, so drop it.
                let _ = dst.try_remove(key);
                self.sync_dropped(to, dst);
                drop((src_guard, dst_guard));
                self.note_error(to, Op::Write, &e);
                return Relocation::Failed;
            }
        }
        self.sync_dropped(to, dst);
        let bytes = dst.frame_len(key).unwrap_or(0);
        let committed = {
            let mut shard = self.shard(key);
            let unchanged = shard.get(key) == Some(&(from as u8))
                && self.generation.load(Ordering::Acquire) == generation
                && self.health.eligible() & both == both
                && dst.contains(key);
            if unchanged {
                shard.insert(key.clone(), to as u8);
            }
            unchanged
        };
        if !committed {
            // Something changed the key meanwhile, so this copy may be
            // older than what the front names, or name what was purged.
            let removed = dst.try_remove(key);
            {
                let mut shard = self.shard(key);
                if shard.get(key) == Some(&(to as u8)) && !dst.contains(key) {
                    shard.remove(key);
                }
            }
            if let Err(e) = removed {
                drop((src_guard, dst_guard));
                self.note_error(to, Op::Remove, &e);
            }
            return Relocation::Skipped;
        }
        if let Err(e) = src.try_remove(key) {
            // Out of the index all the same; a restart that finds the
            // record again keeps the copy on its placed disk.
            drop((src_guard, dst_guard));
            self.note_error(from, Op::Remove, &e);
        }
        Relocation::Moved { bytes }
    }
}

/// How a [`Rebalancer`] runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RebalanceSettings {
    /// The most bytes moved per second, over all disks.
    pub bytes_per_sec: u64,
}

impl Default for RebalanceSettings {
    fn default() -> Self {
        RebalanceSettings {
            bytes_per_sec: DEFAULT_RATE,
        }
    }
}

/// The current or last pass, for the admin API.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RebalanceProgress {
    /// `"idle"` before the first pass, then `"running"`, `"done"`, or
    /// `"stopped"` when the node stopped during a pass.
    pub state: &'static str,
    /// Passes started.
    pub passes: u64,
    /// Keys and bytes the pass found to move when it started.
    pub planned_keys: u64,
    pub planned_bytes: u64,
    /// Keys moved so far, and the bytes written for them.
    pub moved_keys: u64,
    pub moved_bytes: u64,
    /// Keys that needed no move by the time their turn came.
    pub skipped_keys: u64,
    /// Keys a disk failed to read or write.
    pub failed_keys: u64,
    /// Seconds the pass has run, or ran.
    pub elapsed_secs: f64,
    /// The rate cap.
    pub bytes_per_sec: u64,
}

const RUNNING: u64 = 1;
const DONE: u64 = 2;
const STOPPED: u64 = 3;

/// Counters of one pass, and totals over all of them.
#[derive(Default)]
struct Counters {
    /// Idle (0) before the first pass, then one of the states below.
    state: AtomicU64,
    passes: AtomicU64,
    planned_keys: AtomicU64,
    planned_bytes: AtomicU64,
    moved_keys: AtomicU64,
    moved_bytes: AtomicU64,
    skipped_keys: AtomicU64,
    failed_keys: AtomicU64,
    moved_keys_total: AtomicU64,
    moved_bytes_total: AtomicU64,
    skipped_keys_total: AtomicU64,
    failed_keys_total: AtomicU64,
    /// The pass's start, and its length once it ended.
    times: Mutex<(Option<Instant>, Option<Duration>)>,
}

#[derive(Default)]
struct Control {
    /// A pass was asked for and has not started.
    requested: bool,
    stop: bool,
}

struct Shared {
    set: Arc<DiskSet>,
    io: Option<Arc<IoQueues>>,
    settings: RebalanceSettings,
    control: Mutex<Control>,
    wake: Condvar,
    counters: Counters,
}

/// Moves misplaced objects to their placed disks on a thread of its own,
/// one pass at a time.
pub struct Rebalancer {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Rebalancer {
    /// Starts the rebalance thread, idle until [`Rebalancer::request`].
    /// With `io`, each move runs on its placed disk's writer thread, in
    /// order with that disk's writes; without, on the rebalance thread.
    pub fn start(
        set: Arc<DiskSet>,
        io: Option<Arc<IoQueues>>,
        settings: RebalanceSettings,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            set,
            io,
            settings: RebalanceSettings {
                bytes_per_sec: settings.bytes_per_sec.max(1),
            },
            control: Mutex::new(Control::default()),
            wake: Condvar::new(),
            counters: Counters::default(),
        });
        let thread = {
            let shared = shared.clone();
            std::thread::Builder::new()
                .name("cachet-rebalance".into())
                .spawn(move || shared.run())?
        };
        Ok(Rebalancer {
            shared,
            thread: Mutex::new(Some(thread)),
        })
    }

    /// Asks for a pass: at once if none is running, after the current one
    /// otherwise, since the disks in use may have changed during it.
    pub fn request(&self) {
        self.shared.lock().requested = true;
        self.shared.wake.notify_all();
    }

    /// Whether a pass is running or asked for.
    pub fn busy(&self) -> bool {
        let control = self.shared.lock();
        control.requested || self.shared.counters.state.load(Ordering::Acquire) == RUNNING
    }

    /// The current or last pass.
    pub fn progress(&self) -> RebalanceProgress {
        let c = &self.shared.counters;
        let get = |a: &AtomicU64| a.load(Ordering::Relaxed);
        let (started, took) = *c.times.lock().unwrap_or_else(PoisonError::into_inner);
        let elapsed = took
            .or_else(|| started.map(|s| s.elapsed()))
            .unwrap_or_default();
        RebalanceProgress {
            state: match c.state.load(Ordering::Acquire) {
                RUNNING => "running",
                DONE => "done",
                STOPPED => "stopped",
                _ => "idle",
            },
            passes: get(&c.passes),
            planned_keys: get(&c.planned_keys),
            planned_bytes: get(&c.planned_bytes),
            moved_keys: get(&c.moved_keys),
            moved_bytes: get(&c.moved_bytes),
            skipped_keys: get(&c.skipped_keys),
            failed_keys: get(&c.failed_keys),
            elapsed_secs: elapsed.as_secs_f64(),
            bytes_per_sec: self.shared.settings.bytes_per_sec,
        }
    }

    /// Stops a pass in progress and the thread, and waits for it. A move
    /// already queued on a disk's writer still runs there. Blocks; the
    /// cache calls it on the blocking pool before closing the queues.
    pub fn stop(&self) {
        self.shared.lock().stop = true;
        self.shared.wake.notify_all();
        let thread = self
            .thread
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(t) = thread {
            let _ = t.join();
        }
    }

    /// Writes the rebalance families, each name starting
    /// `<prefix>_disk_rebalance`.
    pub fn render_metrics(&self, out: &mut String, prefix: &str) {
        let c = &self.shared.counters;
        let running = u64::from(c.state.load(Ordering::Acquire) == RUNNING);
        let families: [(&str, &str, Kind, u64); 9] = [
            (
                "running",
                "Whether a rebalance pass is moving objects to their placed disks.",
                Kind::Gauge,
                running,
            ),
            (
                "passes_total",
                "Rebalance passes started.",
                Kind::Counter,
                c.passes.load(Ordering::Relaxed),
            ),
            (
                "planned_keys",
                "Objects the current or last rebalance pass found off their placed disk.",
                Kind::Gauge,
                c.planned_keys.load(Ordering::Relaxed),
            ),
            (
                "planned_bytes",
                "Bytes of the objects the current or last rebalance pass found off their placed disk.",
                Kind::Gauge,
                c.planned_bytes.load(Ordering::Relaxed),
            ),
            (
                "moved_keys_total",
                "Objects moved to their placed disk.",
                Kind::Counter,
                c.moved_keys_total.load(Ordering::Relaxed),
            ),
            (
                "moved_bytes_total",
                "Bytes written moving objects to their placed disk.",
                Kind::Counter,
                c.moved_bytes_total.load(Ordering::Relaxed),
            ),
            (
                "skipped_keys_total",
                "Objects a rebalance pass found needing no move by their turn: gone, written again or a disk out of use.",
                Kind::Counter,
                c.skipped_keys_total.load(Ordering::Relaxed),
            ),
            (
                "failed_keys_total",
                "Objects a disk failed to read or write during a move.",
                Kind::Counter,
                c.failed_keys_total.load(Ordering::Relaxed),
            ),
            (
                "rate_limit_bytes",
                "The most bytes a rebalance moves per second.",
                Kind::Gauge,
                self.shared.settings.bytes_per_sec,
            ),
        ];
        for (suffix, help, kind, value) in families {
            let name = format!("{prefix}_disk_rebalance_{suffix}");
            family(out, &name, help, kind);
            let _ = writeln!(out, "{name} {value}");
        }
    }
}

impl Drop for Rebalancer {
    /// Stops the thread without waiting; [`Rebalancer::stop`] waits.
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.wake.notify_all();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Control> {
        self.control.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stopped(&self) -> bool {
        self.lock().stop
    }

    /// Sleeps until `deadline` or a stop; returns false on a stop.
    fn sleep_until(&self, deadline: Instant) -> bool {
        let mut control = self.lock();
        loop {
            if control.stop {
                return false;
            }
            let now = Instant::now();
            if now >= deadline {
                return true;
            }
            control = self
                .wake
                .wait_timeout(control, deadline - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    fn run(&self) {
        loop {
            {
                let mut control = self.lock();
                while !control.requested && !control.stop {
                    control = self
                        .wake
                        .wait(control)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                if control.stop {
                    return;
                }
                // Running from the moment the request is taken, so that
                // [`Rebalancer::busy`] never sees neither.
                control.requested = false;
                self.begin_pass();
            }
            if !self.pass() {
                self.counters.state.store(STOPPED, Ordering::Release);
                self.end_pass();
                return;
            }
            self.counters.state.store(DONE, Ordering::Release);
            self.end_pass();
        }
    }

    fn end_pass(&self) {
        let mut times = self
            .counters
            .times
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        times.1 = times.0.map(|s| s.elapsed());
    }

    fn begin_pass(&self) {
        let c = &self.counters;
        for a in [
            &c.planned_keys,
            &c.planned_bytes,
            &c.moved_keys,
            &c.moved_bytes,
            &c.skipped_keys,
            &c.failed_keys,
        ] {
            a.store(0, Ordering::Relaxed);
        }
        *c.times.lock().unwrap_or_else(PoisonError::into_inner) = (Some(Instant::now()), None);
        c.passes.fetch_add(1, Ordering::Relaxed);
        c.state.store(RUNNING, Ordering::Release);
    }

    /// One pass over every front shard. Returns false if it was stopped.
    fn pass(&self) -> bool {
        let c = &self.counters;
        let plan = self.set.plan(self.set.eligible());
        c.planned_keys.store(plan.keys, Ordering::Relaxed);
        c.planned_bytes.store(plan.bytes, Ordering::Relaxed);
        if plan.keys > 0 {
            tracing::info!(
                keys = plan.keys,
                bytes = plan.bytes,
                rate = self.settings.bytes_per_sec,
                "rebalance started"
            );
        }
        // When the next move may start: each move's bytes cost their time
        // at the rate cap.
        let mut next = Instant::now();
        for shard in 0..FRONT_SHARDS {
            // Placed among the disks in use now, in case they changed.
            for m in self.set.misplaced_in(shard, self.set.eligible()) {
                if self.stopped() {
                    return false;
                }
                let Some(outcome) = self.execute(m) else {
                    return false;
                };
                let (count, total) = match outcome {
                    Relocation::Moved { bytes } => {
                        c.moved_bytes.fetch_add(bytes, Ordering::Relaxed);
                        c.moved_bytes_total.fetch_add(bytes, Ordering::Relaxed);
                        let cost = Duration::from_secs_f64(
                            bytes as f64 / self.settings.bytes_per_sec as f64,
                        );
                        next = next.max(Instant::now()) + cost;
                        (&c.moved_keys, &c.moved_keys_total)
                    }
                    Relocation::Skipped => (&c.skipped_keys, &c.skipped_keys_total),
                    Relocation::Failed => (&c.failed_keys, &c.failed_keys_total),
                };
                count.fetch_add(1, Ordering::Relaxed);
                total.fetch_add(1, Ordering::Relaxed);
                if !self.sleep_until(next) {
                    return false;
                }
            }
        }
        if plan.keys > 0 {
            tracing::info!(
                moved = c.moved_keys.load(Ordering::Relaxed),
                bytes = c.moved_bytes.load(Ordering::Relaxed),
                skipped = c.skipped_keys.load(Ordering::Relaxed),
                failed = c.failed_keys.load(Ordering::Relaxed),
                "rebalance done"
            );
        }
        true
    }

    /// Runs one move, on its placed disk's writer when there are queues.
    /// `None` if the pass was stopped or the queues closed first.
    fn execute(&self, m: Move) -> Option<Relocation> {
        let Some(io) = &self.io else {
            return Some(self.set.relocate(&m.key, m.from, m.to));
        };
        let (tx, rx) = mpsc::sync_channel(1);
        loop {
            let (key, tx) = (m.key.clone(), tx.clone());
            let (from, to) = (m.from, m.to);
            let job = Box::new(move |set: &DiskSet| {
                let _ = tx.send(set.relocate(&key, from, to));
            });
            if io.try_write(m.to, job) {
                break;
            }
            if io.closed() || !self.sleep_until(Instant::now() + QUEUE_RETRY) {
                return None;
            }
        }
        drop(tx);
        loop {
            match rx.recv_timeout(STOP_POLL) {
                Ok(outcome) => return Some(outcome),
                Err(mpsc::RecvTimeoutError::Timeout) if !self.stopped() => {}
                Err(_) => return None,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::DiskSpec;
    use super::super::io::{IoSettings, Read};
    use super::*;
    use crate::store::segment::tests::{TempDir, entry};

    fn dirs(n: usize, name: &str) -> Vec<TempDir> {
        (0..n)
            .map(|i| TempDir::new(&format!("{name}-{i}")))
            .collect()
    }

    fn specs(dirs: &[TempDir]) -> Vec<DiskSpec> {
        dirs.iter()
            .map(|d| DiskSpec::new(d.0.clone(), 64 << 20))
            .collect()
    }

    fn keys(n: usize) -> Vec<Key> {
        (0..n).map(|i| Key::from(format!("h/object-{i}"))).collect()
    }

    /// Writes `keys` to a set of the first `before` disks, then opens all
    /// of them: the keys placed on the added disks are misplaced.
    fn grown(d: &[TempDir], before: usize, keys: &[Key], body: &'static str) -> Arc<DiskSet> {
        {
            let set = DiskSet::open(&specs(&d[..before])).unwrap();
            let e = entry("t", body);
            assert_eq!(
                set.put_many(keys.iter().map(|k| (k.clone(), &e))).unwrap(),
                keys.len()
            );
            set.shutdown().unwrap();
        }
        Arc::new(DiskSet::open(&specs(d)).unwrap())
    }

    fn body_of(set: &DiskSet, key: &str) -> Option<String> {
        set.get(key)
            .map(|e| String::from_utf8(e.variants[0].body.to_vec()).unwrap())
    }

    fn wait_done(r: &Rebalancer) -> RebalanceProgress {
        let deadline = Instant::now() + Duration::from_secs(60);
        while r.busy() {
            assert!(Instant::now() < deadline, "{:?}", r.progress());
            std::thread::sleep(Duration::from_millis(5));
        }
        r.progress()
    }

    #[test]
    fn adding_a_disk_plans_only_its_share_and_every_move_goes_to_it() {
        let d = dirs(4, "rb-plan");
        let all = keys(4000);
        let set = grown(&d, 3, &all, "v");
        let eligible = set.eligible();
        let moves: Vec<Move> = (0..FRONT_SHARDS)
            .flat_map(|s| set.misplaced_in(s, eligible))
            .collect();
        // Exactly the keys placement gives the new disk, all bound for it.
        let placed_new = all.iter().filter(|k| set.place(k) == 3).count();
        assert_eq!(moves.len(), placed_new);
        assert!(moves.iter().all(|m| m.to == 3 && m.from < 3));
        // At most 1/N of the objects with N equal disks, within sampling.
        let share = moves.len() as f64 / all.len() as f64;
        assert!(share <= 0.25 + 0.03 && share > 0.20, "{share}");
        let plan = set.plan(eligible);
        assert_eq!(plan.keys, moves.len() as u64);
        let bytes: u64 = moves
            .iter()
            .map(|m| {
                set.disks()[m.from]
                    .store()
                    .as_ref()
                    .unwrap()
                    .frame_len(&m.key)
                    .unwrap()
            })
            .sum();
        assert_eq!(plan.bytes, bytes);
        assert!(bytes > 0);
        // A set that gained nothing has nothing to move.
        assert_eq!(set.plan(0b0111), Plan::default());
    }

    #[test]
    fn relocate_moves_a_key_and_a_restart_keeps_it_there() {
        let d = dirs(2, "rb-move");
        let all = keys(200);
        let set = grown(&d, 1, &all, "v");
        let moving: Vec<&Key> = all.iter().filter(|k| set.place(k) == 1).collect();
        assert!(!moving.is_empty());
        for key in &moving {
            let Relocation::Moved { bytes } = set.relocate(key, 0, 1) else {
                panic!("{key} not moved");
            };
            assert!(bytes > 0);
            assert_eq!(set.disk_of(key), Some(1));
            assert!(!set.disks()[0].store().as_ref().unwrap().contains(key));
            assert_eq!(body_of(&set, key).as_deref(), Some("v"));
            // Moving it again has nothing to do.
            assert_eq!(set.relocate(key, 0, 1), Relocation::Skipped);
        }
        assert_eq!(set.len(), all.len());
        assert_eq!(set.front_len(), all.len());
        assert_eq!(set.plan(set.eligible()), Plan::default());
        set.shutdown().unwrap();
        drop(set);
        // The old copies got tombstones and the new ones are on disk 1.
        let set = DiskSet::open(&specs(&d)).unwrap();
        assert_eq!(set.len(), all.len());
        for key in &moving {
            assert_eq!(set.disk_of(key), Some(1));
        }
        assert_eq!(set.plan(set.eligible()), Plan::default());
    }

    #[test]
    fn relocate_skips_what_no_longer_needs_a_move() {
        let d = dirs(3, "rb-skip");
        let all = keys(300);
        let set = grown(&d, 2, &all, "v");
        let m = set.misplaced_in_all();
        let (a, b, c) = (&m[0], &m[1], &m[2]);
        // Bad disks, a move to where it is, and the wrong source.
        assert_eq!(set.relocate(&a.key, a.from, a.from), Relocation::Skipped);
        assert_eq!(set.relocate(&a.key, 9, a.to), Relocation::Skipped);
        assert_eq!(set.relocate(&a.key, a.to, a.from), Relocation::Skipped);
        // Purged before its turn.
        assert!(set.remove(&a.key));
        assert_eq!(set.relocate(&a.key, a.from, a.to), Relocation::Skipped);
        assert!(set.get(&a.key).is_none());
        // Written again, so it is on its placed disk already.
        assert!(set.put(&b.key, &entry("t", "new")).unwrap());
        assert_eq!(set.relocate(&b.key, b.from, b.to), Relocation::Skipped);
        assert_eq!(body_of(&set, &b.key).as_deref(), Some("new"));
        // The placed disk went out of use.
        assert!(set.exclude(2, "maintenance".into()));
        assert_eq!(set.relocate(&c.key, c.from, c.to), Relocation::Skipped);
        assert_eq!(body_of(&set, &c.key).as_deref(), Some("v"));
        assert_eq!(set.plan(set.eligible()), Plan::default());
        // Gone from its store under the front: forgotten.
        assert!(set.include(2).unwrap());
        let e = &set.misplaced_in_all()[0];
        set.disks()[e.from].store().as_ref().unwrap().remove(&e.key);
        assert_eq!(set.relocate(&e.key, e.from, e.to), Relocation::Skipped);
        assert_eq!(set.disk_of(&e.key), None);
    }

    #[test]
    fn a_disk_that_fails_during_a_move_is_counted() {
        let d = dirs(2, "rb-fail");
        let all = keys(100);
        let set = grown(&d, 1, &all, "v");
        let m = set.misplaced_in_all();
        // The source fails to read: segments directory replaced by a file.
        let seg = d[0].0.join("segments");
        std::fs::rename(&seg, d[0].0.join("segments.ok")).unwrap();
        std::fs::write(&seg, b"broken").unwrap();
        assert_eq!(set.relocate(&m[0].key, 0, 1), Relocation::Failed);
        assert_eq!(set.health().disk(0).errors(Op::Read), 1);
        std::fs::remove_file(&seg).unwrap();
        std::fs::rename(d[0].0.join("segments.ok"), &seg).unwrap();
        // The target fails to write: same on disk 1.
        let seg = d[1].0.join("segments");
        std::fs::create_dir_all(&d[1].0).unwrap();
        let _ = std::fs::remove_dir_all(&seg);
        std::fs::write(&seg, b"broken").unwrap();
        assert_eq!(set.relocate(&m[1].key, 0, 1), Relocation::Failed);
        assert_eq!(set.health().disk(1).errors(Op::Write), 1);
        // The key stays readable where it was.
        assert_eq!(set.disk_of(&m[1].key), Some(0));
        assert_eq!(body_of(&set, &m[1].key).as_deref(), Some("v"));
        std::fs::remove_file(&seg).unwrap();
    }

    #[test]
    fn a_pass_moves_everything_under_the_rate_cap_and_reports_progress() {
        let d = dirs(4, "rb-pass");
        let all = keys(400);
        let set = grown(&d, 3, &all, "0123456789abcdef0123456789abcdef");
        let plan = set.plan(set.eligible());
        assert!(plan.keys > 50);
        // A cap that makes the pass take about 0.4 s.
        let rate = (plan.bytes as f64 / 0.4) as u64;
        let r = Rebalancer::start(
            set.clone(),
            None,
            RebalanceSettings {
                bytes_per_sec: rate,
            },
        )
        .unwrap();
        assert_eq!(r.progress().state, "idle");
        let started = Instant::now();
        r.request();
        let p = wait_done(&r);
        let took = started.elapsed();
        assert_eq!(p.state, "done");
        assert_eq!(p.passes, 1);
        assert_eq!((p.planned_keys, p.planned_bytes), (plan.keys, plan.bytes));
        assert_eq!(p.moved_keys, plan.keys);
        assert_eq!(p.moved_bytes, plan.bytes);
        assert_eq!((p.skipped_keys, p.failed_keys), (0, 0));
        assert_eq!(p.bytes_per_sec, rate);
        // Never faster than the cap.
        let floor = plan.bytes as f64 / rate as f64;
        assert!(took.as_secs_f64() >= floor * 0.95, "{took:?} < {floor}");
        assert!(p.elapsed_secs >= floor * 0.95);
        assert_eq!(set.plan(set.eligible()), Plan::default());
        for key in &all {
            assert_eq!(set.disk_of(key), Some(set.place(key)));
        }
        assert_eq!(set.len(), all.len());
        let mut out = String::new();
        r.render_metrics(&mut out, "cachet");
        for line in [
            "cachet_disk_rebalance_running 0".to_string(),
            "cachet_disk_rebalance_passes_total 1".to_string(),
            format!("cachet_disk_rebalance_moved_keys_total {}", plan.keys),
            format!("cachet_disk_rebalance_moved_bytes_total {}", plan.bytes),
            format!("cachet_disk_rebalance_planned_keys {}", plan.keys),
            format!("cachet_disk_rebalance_planned_bytes {}", plan.bytes),
            "cachet_disk_rebalance_skipped_keys_total 0".to_string(),
            "cachet_disk_rebalance_failed_keys_total 0".to_string(),
            format!("cachet_disk_rebalance_rate_limit_bytes {rate}"),
            "# TYPE cachet_disk_rebalance_moved_bytes_total counter".to_string(),
        ] {
            assert!(out.lines().any(|l| l == line), "no {line} in\n{out}");
        }
        // A second pass finds nothing and keeps the totals.
        r.request();
        let p = wait_done(&r);
        assert_eq!((p.passes, p.planned_keys, p.moved_keys), (2, 0, 0));
        r.stop();
        assert_eq!(r.progress().state, "done");
    }

    #[test]
    fn a_stopped_pass_leaves_every_key_readable() {
        let d = dirs(2, "rb-stop");
        let all = keys(300);
        let set = grown(&d, 1, &all, "v");
        // Slow enough that the pass is still running when it is stopped.
        let r = Rebalancer::start(
            set.clone(),
            None,
            RebalanceSettings {
                bytes_per_sec: 2000,
            },
        )
        .unwrap();
        r.request();
        let deadline = Instant::now() + Duration::from_secs(10);
        while r.progress().moved_keys < 2 {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        let asked = Instant::now();
        r.stop();
        assert!(asked.elapsed() < Duration::from_secs(2));
        let p = r.progress();
        assert_eq!(p.state, "stopped");
        assert!(p.moved_keys < p.planned_keys);
        for key in &all {
            assert_eq!(body_of(&set, key).as_deref(), Some("v"), "{key}");
        }
        // Stopping twice, and dropping, are harmless.
        r.stop();
        drop(r);
    }

    #[test]
    fn serving_continues_while_a_pass_moves_objects_through_the_queues() {
        let d = dirs(4, "rb-serve");
        let all = keys(600);
        let set = grown(&d, 3, &all, "old");
        let io = Arc::new(IoQueues::start(set.clone(), IoSettings::default()).unwrap());
        let plan = set.plan(set.eligible());
        // About half a second of moving.
        let rate = (plan.bytes * 2).max(1);
        let r = Rebalancer::start(
            set.clone(),
            Some(io.clone()),
            RebalanceSettings {
                bytes_per_sec: rate,
            },
        )
        .unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        // Keys written again and purged while the pass runs.
        let rewritten: Vec<Key> = all.iter().step_by(7).cloned().collect();
        let purged: Vec<Key> = all.iter().skip(3).step_by(11).cloned().collect();
        let gone = |k: &Key| purged.contains(k) && !rewritten.contains(k);
        r.request();
        let mut rounds = 0;
        let mut reads = 0;
        rt.block_on(async {
            while r.busy() || rounds < 2 {
                for (i, key) in all.iter().enumerate() {
                    if rounds == 1 && i % 7 == 0 {
                        let k = key.clone();
                        let to = set.place_among(&k, set.eligible()).unwrap();
                        assert!(io.try_write(
                            to,
                            Box::new(move |s: &DiskSet| {
                                assert!(s.put(&k, &entry("t", "new")).unwrap());
                            })
                        ));
                    }
                    if rounds == 1 && purged.contains(key) && !rewritten.contains(key) {
                        assert!(set.remove(key));
                    }
                    let got = match io.get(key).await {
                        Read::Done(Some(e)) => Some(e.variants[0].body.clone()),
                        Read::Done(None) | Read::Absent => None,
                        Read::Busy => panic!("a queue filled"),
                    };
                    reads += 1;
                    if rounds >= 1 && gone(key) {
                        assert!(got.is_none(), "{key} purged but served");
                    } else {
                        // Every object stays a hit throughout the move.
                        let got = got.unwrap_or_else(|| panic!("{key} missed in round {rounds}"));
                        assert!(got == "old" || got == "new", "{key}");
                    }
                }
                rounds += 1;
            }
            io.flush().await;
        });
        assert!(reads >= all.len() * 2);
        let p = r.progress();
        assert_eq!(p.state, "done");
        assert!(p.moved_keys > 0);
        assert_eq!(p.failed_keys, 0);
        // Keys written again or purged before their turn drop out of the pass.
        assert!(p.moved_keys + p.skipped_keys <= p.planned_keys);
        r.stop();
        io.close();
        // Everything ended on its placed disk, with its newest value.
        for key in &all {
            if gone(key) {
                assert!(set.get(key).is_none(), "{key} came back");
                continue;
            }
            assert_eq!(set.disk_of(key), Some(set.place(key)), "{key}");
            let want = if rewritten.contains(key) {
                "new"
            } else {
                "old"
            };
            assert_eq!(body_of(&set, key).as_deref(), Some(want), "{key}");
        }
        assert_eq!(set.len(), set.front_len());
    }

    #[test]
    fn an_included_disk_gets_its_objects_back() {
        let d = dirs(3, "rb-include");
        let set = Arc::new(DiskSet::open(&specs(&d)).unwrap());
        let all = keys(300);
        assert!(set.exclude(1, "maintenance".into()));
        let e = entry("t", "v");
        set.put_many(all.iter().map(|k| (k.clone(), &e))).unwrap();
        assert!(set.include(1).unwrap());
        let plan = set.plan(set.eligible());
        let back = all.iter().filter(|k| set.place(k) == 1).count() as u64;
        assert_eq!(plan.keys, back);
        let r = Rebalancer::start(set.clone(), None, RebalanceSettings::default()).unwrap();
        r.request();
        let p = wait_done(&r);
        assert_eq!(p.moved_keys, back);
        assert_eq!(set.disks()[1].store().as_ref().unwrap().len() as u64, back);
        r.stop();
    }

    #[test]
    fn a_full_queue_delays_a_move_and_closed_queues_end_the_pass() {
        let d = dirs(2, "rb-queue");
        let all = keys(100);
        let set = grown(&d, 1, &all, "v");
        let io = Arc::new(
            IoQueues::start(
                set.clone(),
                IoSettings {
                    readers: 1,
                    read_queue: 4,
                    write_queue: 1,
                },
            )
            .unwrap(),
        );
        // Hold disk 1's writer on a job until released, and fill its queue.
        let (hold, held) = mpsc::channel::<()>();
        let (running_tx, running) = mpsc::channel::<()>();
        assert!(io.try_write(
            1,
            Box::new(move |_: &DiskSet| {
                running_tx.send(()).unwrap();
                let _ = held.recv();
            })
        ));
        running.recv().unwrap();
        assert!(io.try_write(1, Box::new(|_: &DiskSet| {})));
        let r =
            Rebalancer::start(set.clone(), Some(io.clone()), RebalanceSettings::default()).unwrap();
        r.request();
        std::thread::sleep(Duration::from_millis(50));
        // Nothing could be queued yet.
        assert_eq!(r.progress().moved_keys, 0);
        assert!(r.busy());
        drop(hold);
        let p = wait_done(&r);
        assert_eq!(p.moved_keys, p.planned_keys);
        assert!(p.moved_keys > 0);
        r.stop();
        // A pass after the queues closed stops at its first move.
        let set = grown(&dirs(2, "rb-closed"), 1, &all, "v");
        let io = Arc::new(IoQueues::start(set.clone(), IoSettings::default()).unwrap());
        io.close();
        let r = Rebalancer::start(set.clone(), Some(io), RebalanceSettings::default()).unwrap();
        r.request();
        let deadline = Instant::now() + Duration::from_secs(10);
        while r.progress().state != "stopped" {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(r.progress().moved_keys, 0);
        r.stop();
    }

    impl DiskSet {
        fn misplaced_in_all(&self) -> Vec<Move> {
            let eligible = self.eligible();
            (0..FRONT_SHARDS)
                .flat_map(|s| self.misplaced_in(s, eligible))
                .collect()
        }
    }
}
