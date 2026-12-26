//! The disk tier over several disks: one segment store per configured path.
//!
//! A [`DiskSet`] opens a [`SegmentStore`] in each configured directory,
//! usually one per drive, and spreads objects across them by weight. A
//! disk's weight is its capacity in bytes unless the configuration gives
//! one, so a 4 TB drive takes twice the objects of a 2 TB drive.
//!
//! **Placement.** A new object goes to the disk [`DiskSet::place`] names
//! for its key, by weighted rendezvous hashing over the disks ([`place`]).
//! Each disk is identified by its configured path, not its position, so
//! listing the disks in another order moves nothing, adding a disk moves
//! only the keys it takes (its share of the weight), and excluding or
//! removing one moves only the keys it held. The hashes and the score are
//! integer arithmetic that does not depend on the process, platform or
//! Rust release, so a restart places every key where it was.
//!
//! **The index front.** Each store indexes its own objects. The set keeps
//! one more map in front of them, from key to the disk that holds it, so a
//! read goes straight to one disk and an object stays readable where it
//! is after the placement changes (a disk added, a weight changed) until
//! it is written again or moved. The front costs one small integer per
//! object beyond the key, which the store's index already holds, and it
//! is split into shards so readers on different keys do not contend.
//!
//! The front follows the stores: a store that evicts a segment or finds
//! a record corrupt reports the keys it dropped
//! ([`SegmentStore::take_dropped_keys`]) and the set forgets them after
//! each write and compaction. A read that finds its disk no longer holds
//! the key forgets it too.
//!
//! **Startup.** Each store loads its snapshot or scans its log as it does
//! alone, then the front is built from their indexes. A key found on two
//! disks, which an interrupted move between disks can leave, is kept on
//! the disk its placement names (or the first disk listed when neither
//! is) and removed from the other.
//!
//! **Writes.** A write goes to the key's placed disk. When the front had
//! the key on another disk, that copy is removed once the new one is
//! durable, so a key lives on one disk. A removal asks every disk, so a
//! write still in flight to a new disk cannot outlive it.
//!
//! **Failures.** Every I/O error a disk returns is counted ([`health`]),
//! and a disk that returns too many within a window is excluded: the front
//! forgets its objects, so reads of them are misses, and new objects are
//! placed among the other disks, each where it would go in a set without
//! the excluded disk. A disk whose store fails to open at startup starts
//! excluded, so one dead drive does not keep the node down. An excluded
//! disk comes back only by [`DiskSet::include`], an admin command, which
//! empties it first.
//!
//! **Rebalance.** An object stays readable where it is after the placement
//! changes, but a node that gains a disk would otherwise fill it only with
//! new objects. [`rebalance`] moves the objects whose placed disk is not
//! the one holding them, in the background and under a byte rate cap: a
//! copy to the placed disk, then the front switches, then the old copy is
//! removed, so a read finds the object on one disk or the other throughout.
//!
//! All methods block; async callers run them on the blocking pool.

use std::collections::HashMap;
use std::collections::hash_map::Entry as MapEntry;
use std::fs;
use std::io as stdio;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard};
use std::time::Instant;

use super::segment::{MAX_SEGMENT, SegmentStore};
use crate::object::{Entry, Key};

pub mod health;
pub mod io;
pub mod place;
pub mod rebalance;

use health::{DiskRef, DiskStatus, EXCLUDED_MARKER, Health, HealthPolicy, Op};
use place::{Member, Placement};

/// The most disks a set holds.
pub const MAX_DISKS: usize = 64;

/// Shards of the index front; a power of two.
const FRONT_SHARDS: usize = 64;

/// One configured disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskSpec {
    /// The directory the disk's segment store lives in.
    pub path: PathBuf,
    /// The store's capacity in bytes.
    pub max_bytes: u64,
    /// Its share of new objects, relative to the other disks. `None`
    /// weighs the disk by its capacity.
    pub weight: Option<u64>,
}

impl DiskSpec {
    /// A disk weighed by its capacity.
    pub fn new(path: impl Into<PathBuf>, max_bytes: u64) -> Self {
        DiskSpec {
            path: path.into(),
            max_bytes,
            weight: None,
        }
    }

    /// The weight placement uses.
    pub fn effective_weight(&self) -> u64 {
        self.weight.unwrap_or(self.max_bytes)
    }
}

/// A disk of the set and its segment store.
pub struct Disk {
    path: PathBuf,
    weight: u64,
    max_bytes: u64,
    /// `None` while the disk is excluded and its store could not be
    /// opened, at startup or when it was included again.
    store: RwLock<Option<SegmentStore>>,
}

impl Disk {
    /// The directory it was opened from.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Its placement weight.
    pub fn weight(&self) -> u64 {
        self.weight
    }

    /// Its configured capacity.
    pub fn max_bytes(&self) -> u64 {
        self.max_bytes
    }

    /// Its segment store, `None` if it is not open. An excluded disk's
    /// store may still be open; [`DiskSet`] does not use it.
    pub fn store(&self) -> RwLockReadGuard<'_, Option<SegmentStore>> {
        self.store.read().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Several segment stores behind one index front.
pub struct DiskSet {
    disks: Vec<Disk>,
    placement: Placement,
    front: Vec<Mutex<HashMap<Key, u8>>>,
    health: Health,
    /// The segment size stores are opened with, `None` for the default.
    segment_bytes: Option<u64>,
    /// Bumped whenever a disk is excluded or included, so a move between
    /// disks that started under one set of disks in use can tell that it
    /// is finishing under another ([`rebalance`]).
    generation: AtomicU64,
}

/// FNV-1a over the key, then a 64-bit finalizer (splitmix64's) so that
/// every output bit depends on every input bit. Stable across processes
/// and releases, unlike the standard library's hasher.
pub fn key_hash(key: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

fn invalid(msg: String) -> stdio::Error {
    stdio::Error::new(stdio::ErrorKind::InvalidInput, msg)
}

impl DiskSet {
    /// Opens a segment store in each spec's directory, creating it if
    /// needed, and builds the front from their indexes. The disks keep the
    /// order given; their positions are their ids. A disk whose store
    /// fails to open, or that was excluded when the node stopped, starts
    /// excluded; a bad configuration is an error.
    pub fn open(specs: &[DiskSpec]) -> stdio::Result<Self> {
        Self::open_inner(specs, None, HealthPolicy::default())
    }

    /// As [`DiskSet::open`] with the given exclusion policy.
    pub fn open_with_policy(specs: &[DiskSpec], policy: HealthPolicy) -> stdio::Result<Self> {
        Self::open_inner(specs, None, policy)
    }

    /// As [`DiskSet::open`] with a given segment size, for tests.
    pub fn open_with(specs: &[DiskSpec], segment_bytes: u64) -> stdio::Result<Self> {
        Self::open_inner(
            specs,
            Some(segment_bytes.min(MAX_SEGMENT)),
            HealthPolicy::default(),
        )
    }

    fn open_inner(
        specs: &[DiskSpec],
        segment_bytes: Option<u64>,
        policy: HealthPolicy,
    ) -> stdio::Result<Self> {
        if specs.is_empty() {
            return Err(invalid("a disk set needs at least one disk".into()));
        }
        if specs.len() > MAX_DISKS {
            return Err(invalid(format!(
                "{} disks configured, at most {MAX_DISKS} are supported",
                specs.len()
            )));
        }
        let mut seen: Vec<PathBuf> = Vec::with_capacity(specs.len());
        let mut seeds: Vec<u64> = Vec::with_capacity(specs.len());
        for spec in specs {
            if spec.max_bytes == 0 {
                return Err(invalid(format!(
                    "disk {}: capacity must be above zero",
                    spec.path.display()
                )));
            }
            if spec.weight == Some(0) {
                return Err(invalid(format!(
                    "disk {}: weight must be above zero",
                    spec.path.display()
                )));
            }
            fs::create_dir_all(&spec.path)?;
            let real = fs::canonicalize(&spec.path)?;
            if seen.contains(&real) {
                return Err(invalid(format!(
                    "disk {} is configured twice",
                    spec.path.display()
                )));
            }
            seen.push(real);
            // Two paths whose seeds collide would draw the same for every
            // key; vanishingly unlikely, but refused rather than skewed.
            let seed = place::seed_of(&spec.path);
            if seeds.contains(&seed) {
                return Err(invalid(format!(
                    "disk {}: its placement seed collides with another disk's; use another path",
                    spec.path.display()
                )));
            }
            seeds.push(seed);
        }
        let mut set = DiskSet {
            disks: Vec::with_capacity(specs.len()),
            placement: Placement::new(
                specs
                    .iter()
                    .zip(&seeds)
                    .map(|(spec, &seed)| Member {
                        seed,
                        weight: spec.effective_weight(),
                    })
                    .collect(),
            ),
            front: (0..FRONT_SHARDS)
                .map(|_| Mutex::new(HashMap::new()))
                .collect(),
            health: Health::new(specs.len(), policy),
            segment_bytes,
            generation: AtomicU64::new(0),
        };
        let now = Instant::now();
        for (d, spec) in specs.iter().enumerate() {
            set.disks.push(Disk {
                path: spec.path.clone(),
                weight: spec.effective_weight(),
                max_bytes: spec.max_bytes,
                store: RwLock::new(None),
            });
            if let Ok(reason) = fs::read_to_string(spec.path.join(EXCLUDED_MARKER)) {
                let reason = format!("excluded before the restart: {}", reason.trim());
                tracing::warn!(disk = d, path = %spec.path.display(), %reason, "disk stays excluded");
                set.health.exclude(d, reason, now);
                continue;
            }
            match set.open_store(d) {
                Ok(store) => {
                    *set.disks[d]
                        .store
                        .get_mut()
                        .unwrap_or_else(PoisonError::into_inner) = Some(store);
                }
                Err(e) => {
                    // Counted like any error; excluded whatever the count.
                    set.note_error(d, Op::Open, &e);
                    set.exclude(d, format!("cannot open its store: {e}"));
                }
            }
        }
        set.build_front();
        Ok(set)
    }

    /// Opens disk `d`'s segment store, tracking the keys it drops.
    fn open_store(&self, d: usize) -> stdio::Result<SegmentStore> {
        let disk = &self.disks[d];
        let store = match self.segment_bytes {
            Some(bytes) => SegmentStore::open_with(&disk.path, disk.max_bytes, bytes)?,
            None => SegmentStore::open(&disk.path, disk.max_bytes)?,
        };
        store.track_dropped_keys();
        Ok(store)
    }

    /// Fills the front from the stores' indexes, settling keys found on
    /// two disks.
    fn build_front(&self) {
        let eligible = self.health.eligible();
        let mut duplicates: Vec<(usize, Key)> = Vec::new();
        for (d, disk) in self.disks.iter().enumerate() {
            if eligible & (1 << d) == 0 {
                continue;
            }
            let guard = disk.store();
            let Some(store) = guard.as_ref() else {
                continue;
            };
            for key in store.keys() {
                let mut shard = self.shard(&key);
                match shard.entry(key) {
                    MapEntry::Vacant(v) => {
                        v.insert(d as u8);
                    }
                    MapEntry::Occupied(mut o) => {
                        let first = usize::from(*o.get());
                        let loser = if self.place_among(o.key(), eligible) == Some(d) {
                            o.insert(d as u8);
                            first
                        } else {
                            d
                        };
                        duplicates.push((loser, o.key().clone()));
                    }
                }
            }
        }
        for (d, key) in duplicates {
            if let Some(store) = self.disks[d].store().as_ref() {
                store.remove(&key);
            }
        }
    }

    fn shard(&self, key: &str) -> MutexGuard<'_, HashMap<Key, u8>> {
        // The top bits pick the shard; placement scales the whole hash.
        let i = (key_hash(key) >> 58) as usize & (FRONT_SHARDS - 1);
        self.front[i].lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The disks, in configuration order.
    pub fn disks(&self) -> &[Disk] {
        &self.disks
    }

    /// The disks' health: error counters and which are in use.
    pub fn health(&self) -> &Health {
        &self.health
    }

    /// The mask of disks in use, bit `i` for disk `i`.
    pub fn eligible(&self) -> u64 {
        self.health.eligible()
    }

    /// The disk a write of `key` goes to, by weighted rendezvous hashing
    /// over every disk, in use or not.
    pub fn place(&self, key: &str) -> usize {
        self.placement
            .place(key)
            .expect("a disk set has at least one disk")
    }

    /// The disk a write of `key` goes to among the disks whose bit is set
    /// in `eligible` (bit `i` for disk `i`), or `None` if none is. A key
    /// goes where it would in a set of only those disks, so excluding a
    /// disk moves only the keys it held.
    pub fn place_among(&self, key: &str, eligible: u64) -> Option<usize> {
        self.placement.place_among(key, eligible)
    }

    /// The disk the front has `key` on.
    pub fn disk_of(&self, key: &str) -> Option<usize> {
        self.shard(key).get(key).map(|&d| usize::from(d))
    }

    /// Counts an I/O error of disk `d`, and excludes the disk if it
    /// reached the threshold.
    fn note_error(&self, d: usize, op: Op, error: &stdio::Error) {
        if self.health.record_error(d, op, error, Instant::now()) {
            let reason = self.health.reason(d).unwrap_or_default();
            self.after_exclusion(d, &reason);
        }
    }

    /// Takes disk `d` out of use for `reason`, as an operator would for
    /// maintenance: its objects become misses and new objects go to the
    /// other disks. Returns false if it was out already.
    pub fn exclude(&self, d: usize, reason: String) -> bool {
        if d >= self.disks.len() || !self.health.exclude(d, reason.clone(), Instant::now()) {
            return false;
        }
        self.after_exclusion(d, &reason);
        true
    }

    /// Forgets an excluded disk's objects and marks its directory, where
    /// the disk still takes a write, so a restart keeps it out.
    fn after_exclusion(&self, d: usize, reason: &str) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        let disk = &self.disks[d];
        tracing::error!(disk = d, path = %disk.path.display(), %reason, "disk excluded");
        self.forget_disk(d);
        if let Err(e) = fs::write(disk.path.join(EXCLUDED_MARKER), format!("{reason}\n")) {
            tracing::warn!(disk = d, path = %disk.path.display(), error = %e, "cannot mark the excluded disk");
        }
    }

    /// Drops every front entry that names disk `d`.
    fn forget_disk(&self, d: usize) {
        for shard in &self.front {
            shard
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .retain(|_, disk| usize::from(*disk) != d);
        }
    }

    /// Puts excluded disk `d` back in use, the admin command after a disk
    /// was repaired or replaced. The store is opened afresh and emptied
    /// first, since objects it held may have been replaced or purged while
    /// it was out; then new objects placed on it go to it again. Returns
    /// false if it was in use already. On an error it stays excluded.
    pub fn include(&self, d: usize) -> stdio::Result<bool> {
        if d >= self.disks.len() {
            return Err(invalid(format!(
                "no disk {d}: the set has {}",
                self.disks.len()
            )));
        }
        let disk = &self.disks[d];
        let mut slot = disk.store.write().unwrap_or_else(PoisonError::into_inner);
        if self.health.is_eligible(d) {
            return Ok(false);
        }
        // Close the old store's files before the directory is reused.
        *slot = None;
        let reopened = self.open_store(d).and_then(|store| {
            store.clear()?;
            match fs::remove_file(disk.path.join(EXCLUDED_MARKER)) {
                Err(e) if e.kind() != stdio::ErrorKind::NotFound => Err(e),
                _ => Ok(store),
            }
        });
        let store = match reopened {
            Ok(store) => store,
            Err(e) => {
                self.health.record_error(d, Op::Open, &e, Instant::now());
                return Err(e);
            }
        };
        // Writes in flight when the disk went out may have named it since.
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.forget_disk(d);
        *slot = Some(store);
        self.health.include(d);
        drop(slot);
        tracing::info!(disk = d, path = %disk.path.display(), "disk included again");
        Ok(true)
    }

    /// The disk an admin command names, by position or configured path.
    pub fn find(&self, r: &DiskRef) -> Result<usize, String> {
        match (r.disk, &r.path) {
            (Some(d), _) if d < self.disks.len() => Ok(d),
            (Some(d), _) => Err(format!("no disk {d}: the set has {}", self.disks.len())),
            (None, Some(path)) => {
                let seed = place::seed_of(Path::new(path));
                self.disks
                    .iter()
                    .position(|disk| place::seed_of(&disk.path) == seed)
                    .ok_or_else(|| format!("no disk is configured at {path}"))
            }
            (None, None) => Err("no disk named".into()),
        }
    }

    /// Every disk's state, counters and contents, for the admin API.
    pub fn statuses(&self) -> Vec<DiskStatus> {
        let now = Instant::now();
        self.disks
            .iter()
            .enumerate()
            .map(|(d, disk)| {
                let mut status = self.health.status(d, &disk.path, now);
                if let Some(store) = disk.store().as_ref().filter(|_| self.health.is_eligible(d)) {
                    status.objects = store.len() as u64;
                    status.bytes = store.bytes();
                }
                status.capacity = disk.max_bytes;
                status
            })
            .collect()
    }

    /// Writes the disk families ([`Health::render`]), each name starting
    /// `<prefix>_disk`.
    pub fn render_metrics(&self, out: &mut String, prefix: &str) {
        let paths: Vec<&Path> = self.disks.iter().map(|d| d.path.as_path()).collect();
        let stores: Vec<Option<(u64, u64, u64)>> = self
            .disks
            .iter()
            .enumerate()
            .map(|(d, disk)| {
                disk.store()
                    .as_ref()
                    .filter(|_| self.health.is_eligible(d))
                    .map(|s| (s.len() as u64, s.bytes(), s.capacity()))
            })
            .collect();
        self.health.render(out, prefix, &paths, &stores);
    }

    /// Runs `f` on disk `d`'s store if the disk is in use and open.
    fn with_store<R>(&self, d: usize, f: impl FnOnce(&SegmentStore) -> R) -> Option<R> {
        if !self.health.is_eligible(d) {
            return None;
        }
        self.disks[d].store().as_ref().map(f)
    }

    /// Forgets the keys disk `d` dropped on its own, where the front still
    /// has them on `d` and the store has not been given them again.
    fn sync_dropped(&self, d: usize, store: &SegmentStore) {
        for key in store.take_dropped_keys() {
            let mut shard = self.shard(&key);
            if shard.get(&key) == Some(&(d as u8)) && !store.contains(&key) {
                shard.remove(&key);
            }
        }
    }

    /// Writes an entry to its placed disk and syncs it. Returns false if it
    /// was too large to keep or no disk is in use.
    pub fn put(&self, key: &Key, entry: &Entry) -> stdio::Result<bool> {
        Ok(self.put_many(std::iter::once((key.clone(), entry)))? == 1)
    }

    /// Writes entries to their placed disks, among those in use, with one
    /// sync per disk. Returns how many were kept; one too large to keep is
    /// skipped, and so is every entry when no disk is in use. Every disk's
    /// batch is attempted; the first error is returned after.
    pub fn put_many<'e>(
        &self,
        entries: impl IntoIterator<Item = (Key, &'e Entry)>,
    ) -> stdio::Result<usize> {
        let eligible = self.health.eligible();
        let mut batches: Vec<Vec<(Key, &'e Entry)>> =
            (0..self.disks.len()).map(|_| Vec::new()).collect();
        for (key, entry) in entries {
            if let Some(d) = self.place_among(&key, eligible) {
                batches[d].push((key, entry));
            }
        }
        let mut kept = 0;
        let mut first_error = None;
        let mut stale: Vec<(usize, Key)> = Vec::new();
        for (d, batch) in batches.into_iter().enumerate() {
            if batch.is_empty() {
                continue;
            }
            let keys: Vec<Key> = batch.iter().map(|(k, _)| k.clone()).collect();
            let guard = self.disks[d].store();
            let Some(store) = guard.as_ref() else {
                continue;
            };
            let result = store.put_many(batch);
            // A failed batch may still have written some of its keys; the
            // store's index says which.
            for key in keys {
                if !store.contains(&key) {
                    continue;
                }
                let previous = self.shard(&key).insert(key.clone(), d as u8);
                if let Some(old) = previous.map(usize::from).filter(|&old| old != d) {
                    stale.push((old, key));
                }
            }
            self.sync_dropped(d, store);
            drop(guard);
            match result {
                Ok(n) => kept += n,
                Err(e) => {
                    self.note_error(d, Op::Write, &e);
                    first_error.get_or_insert(e);
                }
            }
        }
        // The copies the new ones replace, on disks still in use.
        for (old, key) in stale {
            if let Some(Err(e)) = self.with_store(old, |s| s.try_remove(&key)) {
                self.note_error(old, Op::Remove, &e);
            }
        }
        match first_error {
            Some(e) => Err(e),
            None => Ok(kept),
        }
    }

    /// Reads an entry from the disk the front names. A record that is gone
    /// or fails its checks is forgotten; one on an excluded disk, or that
    /// the disk fails to read, is a miss. A key moved to another disk
    /// while it was being read ([`rebalance`]) is read there.
    pub fn get(&self, key: &str) -> Option<Entry> {
        let d = self.disk_of(key)?;
        self.get_on(d, key).or_else(|| {
            let moved = self.moved_from(d, key)?;
            self.get_on(moved, key)
        })
    }

    /// The disk the front now has `key` on, if a read of it on disk `d`
    /// missed because it was moved there meanwhile.
    pub fn moved_from(&self, d: usize, key: &str) -> Option<usize> {
        self.disk_of(key).filter(|&now| now != d)
    }

    /// Reads an entry from disk `d` alone, as [`DiskSet::get`] does once
    /// the front named `d`: the I/O queues ([`io`]) look the disk up when
    /// the read is queued and read it on that disk's own threads. A key
    /// that has moved to another disk since is a miss.
    pub fn get_on(&self, d: usize, key: &str) -> Option<Entry> {
        let guard = self.disks.get(d)?.store();
        let store = guard.as_ref().filter(|_| self.health.is_eligible(d))?;
        let found = store.try_get(key);
        if !matches!(found, Ok(Some(_))) {
            self.sync_dropped(d, store);
            let mut shard = self.shard(key);
            if shard.get(key) == Some(&(d as u8)) && !store.contains(key) {
                shard.remove(key);
            }
        }
        drop(guard);
        match found {
            Ok(entry) => entry,
            Err(e) => {
                self.note_error(d, Op::Read, &e);
                None
            }
        }
    }

    /// Removes an entry from every disk in use that holds it, with a
    /// tombstone on each. An excluded disk is emptied before it is used
    /// again, so it needs none.
    pub fn remove(&self, key: &str) -> bool {
        self.shard(key).remove(key);
        let mut removed = false;
        for d in 0..self.disks.len() {
            match self.with_store(d, |s| s.try_remove(key)) {
                Some(Ok(r)) => removed |= r,
                Some(Err(e)) => {
                    removed = true;
                    self.note_error(d, Op::Remove, &e);
                }
                None => {}
            }
        }
        removed
    }

    /// Removes every entry carrying surrogate key `tag`, on every disk in
    /// use.
    pub fn purge_tag(&self, tag: &str) -> usize {
        let mut keys: Vec<Key> = (0..self.disks.len())
            .filter_map(|d| self.with_store(d, |s| s.tagged(tag)))
            .flatten()
            .collect();
        keys.sort_unstable();
        keys.dedup();
        keys.iter().filter(|k| self.remove(k)).count()
    }

    /// Compacts each disk's oldest segment where it is due
    /// ([`SegmentStore::compact`]). Returns whether any disk compacted.
    /// Every disk in use is attempted; the first error is returned after.
    pub fn compact(&self) -> stdio::Result<bool> {
        let mut any = false;
        let mut first_error = None;
        for d in 0..self.disks.len() {
            match self.compact_disk(d) {
                Ok(done) => any |= done,
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
        }
        match first_error {
            Some(e) => Err(e),
            None => Ok(any),
        }
    }

    /// Compacts disk `d`'s oldest segment if it is due and the disk is in
    /// use; its I/O queue's writer does this when it has nothing to write.
    /// An error is counted against the disk.
    pub fn compact_disk(&self, d: usize) -> stdio::Result<bool> {
        let result = self.with_store(d, |s| {
            let r = s.compact();
            self.sync_dropped(d, s);
            r
        });
        match result {
            Some(Err(e)) => {
                self.note_error(d, Op::Compact, &e);
                Err(e)
            }
            Some(Ok(done)) => Ok(done),
            None => Ok(false),
        }
    }

    /// Writes the index snapshot of every disk in use, for a warm restart.
    /// Every disk is attempted; the first error is returned after.
    pub fn shutdown(&self) -> stdio::Result<()> {
        let mut first_error = None;
        for d in 0..self.disks.len() {
            if let Some(Err(e)) = self.with_store(d, SegmentStore::shutdown) {
                first_error.get_or_insert(e);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    /// Whether a disk in use holds `key`.
    pub fn contains(&self, key: &str) -> bool {
        self.disk_of(key)
            .and_then(|d| self.with_store(d, |s| s.contains(key)))
            .unwrap_or(false)
    }

    /// Sums `f` over the open stores of the disks in use.
    fn sum(&self, f: impl Fn(&SegmentStore) -> u64) -> u64 {
        (0..self.disks.len())
            .filter_map(|d| self.with_store(d, &f))
            .sum()
    }

    /// Segment files on the disks in use.
    pub fn segments(&self) -> u64 {
        self.sum(|s| s.segments() as u64)
    }

    /// Sums one of the stores' byte counters (such as
    /// [`SegmentStore::written_bytes`]) over every open store, excluded
    /// or not, so the total only falls when a store is reopened.
    pub fn counter(&self, read: impl Fn(&SegmentStore) -> &AtomicU64) -> u64 {
        self.disks
            .iter()
            .filter_map(|disk| {
                disk.store()
                    .as_ref()
                    .map(|s| read(s).load(Ordering::Relaxed))
            })
            .sum()
    }

    /// Whether every disk in use loaded its snapshot on the last start.
    pub fn warm(&self) -> bool {
        (0..self.disks.len()).all(|d| self.with_store(d, |s| s.warm).unwrap_or(true))
    }

    /// Bytes of live records on the disks in use.
    pub fn bytes(&self) -> u64 {
        self.sum(SegmentStore::bytes)
    }

    /// The segments' total size on the disks in use.
    pub fn disk_bytes(&self) -> u64 {
        self.sum(SegmentStore::disk_bytes)
    }

    /// The total capacity of the disks in use.
    pub fn capacity(&self) -> u64 {
        self.sum(SegmentStore::capacity)
    }

    /// Objects on the disks in use.
    pub fn len(&self) -> usize {
        self.sum(|s| s.len() as u64) as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Keys in the index front. Equals [`DiskSet::len`] once the stores'
    /// dropped keys have been read back.
    pub fn front_len(&self) -> usize {
        self.front
            .iter()
            .map(|s| s.lock().unwrap_or_else(PoisonError::into_inner).len())
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::segment::tests::{TempDir, entry};

    fn dirs(n: usize, name: &str) -> Vec<TempDir> {
        (0..n)
            .map(|i| TempDir::new(&format!("{name}-{i}")))
            .collect()
    }

    fn specs(dirs: &[TempDir], max_bytes: u64) -> Vec<DiskSpec> {
        dirs.iter()
            .map(|d| DiskSpec::new(d.0.clone(), max_bytes))
            .collect()
    }

    fn k(s: &str) -> Key {
        s.into()
    }

    #[test]
    fn key_hash_is_stable() {
        // Pinned: placement after a restart depends on these never changing.
        assert_eq!(key_hash(""), 0xf52a_15e9_a9b5_e89b);
        assert_eq!(key_hash("h/a"), 0x4311_a325_425f_72b9);
        assert_ne!(key_hash("h/a"), key_hash("h/b"));
    }

    #[test]
    fn spreads_objects_by_weight() {
        let d = dirs(4, "md-weight");
        let mut s = specs(&d, 1 << 30);
        s[3].weight = Some(3 << 30);
        let set = DiskSet::open(&s).unwrap();
        // The set places every key as a placement over its disks' seeds
        // and weights does. The share each disk then takes is pinned in
        // place.rs (`weights_1_1_1_3_hold_within_3_percent`): a disk's seed
        // is its path's hash, and these temporary paths change with every
        // run, so a share asserted here would vary run to run (#286).
        let reference = Placement::new(
            s.iter()
                .map(|spec| place::Member {
                    seed: place::seed_of(&spec.path),
                    weight: spec.effective_weight(),
                })
                .collect(),
        );
        assert_eq!(
            set.disks().iter().map(|d| d.weight()).collect::<Vec<_>>(),
            [1 << 30, 1 << 30, 1 << 30, 3 << 30]
        );
        let mut counts = [0usize; 4];
        for i in 0..60_000 {
            let key = format!("h/object-{i}");
            let d = set.place(&key);
            assert_eq!(Some(d), reference.place(&key), "{key}");
            counts[d] += 1;
        }
        assert!(counts.iter().all(|&c| c > 0), "{counts:?}");
    }

    #[test]
    fn put_get_remove_across_disks() {
        let d = dirs(3, "md-basic");
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        let e = entry("t", "body");
        let keys: Vec<Key> = (0..60).map(|i| k(&format!("h/{i}"))).collect();
        assert_eq!(
            set.put_many(keys.iter().map(|key| (key.clone(), &e)))
                .unwrap(),
            60
        );
        assert_eq!(set.len(), 60);
        assert_eq!(set.front_len(), 60);
        let mut used = [false; 3];
        for key in &keys {
            let disk = set.disk_of(key).unwrap();
            assert_eq!(disk, set.place(key));
            assert!(set.disks()[disk].store().as_ref().unwrap().contains(key));
            used[disk] = true;
            assert_eq!(set.get(key).unwrap().variants[0].body, "body");
        }
        assert_eq!(used, [true; 3]);
        assert!(set.remove(&keys[0]));
        assert!(!set.remove(&keys[0]));
        assert!(!set.contains(&keys[0]));
        assert!(set.get(&keys[0]).is_none());
        assert_eq!(set.len(), 59);
        assert!(set.bytes() > 0 && set.disk_bytes() >= set.bytes());
        assert_eq!(set.capacity(), 3 << 20);
        assert!(set.get("h/never").is_none());
    }

    #[test]
    fn purge_tag_reaches_every_disk() {
        let d = dirs(4, "md-purge");
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        let red = entry("red", "r");
        let blue = entry("blue", "b");
        // 20 red and 20 blue keys, with at least one red key on every disk
        // whatever placement this run's directories give (#281): the first
        // key placed on a disk without a red key is red, and otherwise a
        // key is red only while enough red keys are left for those disks.
        let (mut reds, mut blues) = (Vec::new(), Vec::new());
        let mut red_on = [false; 4];
        for i in 0.. {
            if reds.len() == 20 && blues.len() == 20 {
                break;
            }
            let key = k(&format!("h/{i}"));
            let d = set.place(&key);
            let lacking = red_on.iter().filter(|&&on| !on).count();
            let is_red = reds.len() < 20
                && (!red_on[d] || ((i % 2 == 0 || blues.len() == 20) && reds.len() + lacking < 20));
            if is_red {
                assert!(set.put(&key, &red).unwrap());
                red_on[d] = true;
                reds.push(key);
            } else if blues.len() < 20 {
                assert!(set.put(&key, &blue).unwrap());
                blues.push(key);
            }
        }
        assert!(
            set.disks()
                .iter()
                .all(|disk| !disk.store().as_ref().unwrap().tagged("red").is_empty())
        );
        assert_eq!(set.purge_tag("red"), 20);
        assert_eq!(set.purge_tag("red"), 0);
        assert_eq!(set.len(), 20);
        assert_eq!(set.front_len(), 20);
        assert!(blues.iter().all(|key| set.contains(key)));
        assert!(reds.iter().all(|key| !set.contains(key)));
    }

    #[test]
    fn objects_stay_readable_where_they_are_after_a_disk_is_added() {
        let d = dirs(3, "md-add");
        let e = entry("t", "v1");
        let keys: Vec<Key> = (0..90).map(|i| k(&format!("h/{i}"))).collect();
        {
            let set = DiskSet::open(&specs(&d[..2], 1 << 20)).unwrap();
            for key in &keys {
                assert!(set.put(key, &e).unwrap());
            }
            set.shutdown().unwrap();
        }
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        // The new disk had no snapshot to load.
        assert!(!set.warm());
        assert_eq!(set.len(), 90);
        assert!(set.disks()[2].store().as_ref().unwrap().is_empty());
        let moved: Vec<&Key> = keys.iter().filter(|key| set.place(key) == 2).collect();
        assert!(!moved.is_empty());
        for key in &keys {
            assert_eq!(set.get(key).unwrap().variants[0].body, "v1");
            assert!(set.disk_of(key).unwrap() < 2);
        }
        // Writing a key again moves it to its placed disk and drops the
        // old copy.
        let e2 = entry("t", "v2");
        for key in &moved {
            let old = set.disk_of(key).unwrap();
            assert!(set.put(key, &e2).unwrap());
            assert_eq!(set.disk_of(key), Some(2));
            assert!(!set.disks()[old].store().as_ref().unwrap().contains(key));
            assert_eq!(set.get(key).unwrap().variants[0].body, "v2");
        }
        assert_eq!(set.len(), 90);
        assert_eq!(set.disks()[2].store().as_ref().unwrap().len(), moved.len());
    }

    #[test]
    fn a_key_on_two_disks_is_kept_on_its_placed_disk() {
        let d = dirs(2, "md-dup");
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        // Keys placed on each disk.
        let on = |disk: usize| {
            (0..)
                .map(|i| k(&format!("h/{i}")))
                .find(|key| set.place(key) == disk)
                .unwrap()
        };
        let (a, b) = (on(0), on(1));
        drop(set);
        // Write both keys to both stores directly, as an interrupted move
        // would leave them.
        for dir in &d {
            let store = SegmentStore::open(&dir.0, 1 << 20).unwrap();
            store.put(&a, &entry("t", "a")).unwrap();
            store.put(&b, &entry("t", "b")).unwrap();
        }
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        assert_eq!(set.len(), 2);
        assert_eq!(set.disk_of(&a), Some(0));
        assert_eq!(set.disk_of(&b), Some(1));
        assert!(!set.disks()[1].store().as_ref().unwrap().contains(&a));
        assert!(!set.disks()[0].store().as_ref().unwrap().contains(&b));
        // The losing copies got tombstones: a restart does not revive them.
        drop(set);
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        assert_eq!(set.disks()[0].store().as_ref().unwrap().len(), 1);
        assert_eq!(set.disks()[1].store().as_ref().unwrap().len(), 1);
    }

    #[test]
    fn the_front_forgets_what_a_disk_evicts() {
        let d = dirs(2, "md-evict");
        // Small disks with small segments, so writes evict segments.
        let set = DiskSet::open_with(&specs(&d, 4096), 1024).unwrap();
        let e = entry("t", "0123456789abcdef0123456789abcdef");
        for i in 0..400 {
            assert!(set.put(&k(&format!("h/{i}")), &e).unwrap());
        }
        assert!(set.disks().iter().all(|disk| {
            disk.store()
                .as_ref()
                .unwrap()
                .evicted_segments
                .load(std::sync::atomic::Ordering::Relaxed)
                > 0
        }));
        assert_eq!(set.front_len(), set.len());
        assert!(set.len() < 400);
        assert!(set.disk_bytes() <= set.capacity());
        // The newest are still there; the oldest went.
        assert!(set.get("h/399").is_some());
        assert!(set.get("h/0").is_none() && !set.contains("h/0"));
        assert!(set.compact().is_ok());
        assert_eq!(set.front_len(), set.len());
    }

    #[test]
    fn a_corrupt_record_is_dropped_from_the_front() {
        let d = dirs(1, "md-corrupt");
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        assert!(set.put(&k("h/a"), &entry("t", "payload")).unwrap());
        // Damage the record's last byte in place.
        let seg = fs::read_dir(d[0].0.join("segments"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let mut bytes = fs::read(&seg).unwrap();
        *bytes.last_mut().unwrap() ^= 0xff;
        fs::write(&seg, bytes).unwrap();
        assert!(set.get("h/a").is_none());
        assert_eq!(set.front_len(), 0);
        assert!(!set.contains("h/a"));
    }

    #[test]
    fn restarts_warm_with_the_same_placement() {
        let d = dirs(4, "md-warm");
        let e = entry("t", "x");
        let mut placed = Vec::new();
        {
            let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
            assert!(!set.warm());
            for i in 0..100 {
                let key = k(&format!("h/{i}"));
                assert!(set.put(&key, &e).unwrap());
                placed.push((key.clone(), set.disk_of(&key).unwrap()));
            }
            set.shutdown().unwrap();
        }
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        assert!(set.warm());
        for (key, disk) in placed {
            assert_eq!(set.disk_of(&key), Some(disk));
            assert_eq!(set.place(&key), disk);
        }
    }

    #[test]
    fn refuses_bad_configurations() {
        let d = dirs(2, "md-bad");
        let err = |specs: &[DiskSpec]| DiskSet::open(specs).err().unwrap().kind();
        assert_eq!(err(&[]), stdio::ErrorKind::InvalidInput);
        let mut zero = specs(&d, 1 << 20);
        zero[1].max_bytes = 0;
        assert_eq!(err(&zero), stdio::ErrorKind::InvalidInput);
        let mut unweighted = specs(&d, 1 << 20);
        unweighted[0].weight = Some(0);
        assert_eq!(err(&unweighted), stdio::ErrorKind::InvalidInput);
        let twice = vec![
            DiskSpec::new(d[0].0.clone(), 1 << 20),
            DiskSpec::new(d[0].0.join("."), 1 << 20),
        ];
        assert_eq!(err(&twice), stdio::ErrorKind::InvalidInput);
        let many: Vec<DiskSpec> = (0..=MAX_DISKS)
            .map(|i| DiskSpec::new(d[0].0.join(i.to_string()), 1 << 20))
            .collect();
        assert_eq!(err(&many), stdio::ErrorKind::InvalidInput);
        // Weights up to 2^64 - 1 each are fine: placement never adds them.
        let mut heavy = specs(&d, 1 << 20);
        heavy[0].weight = Some(u64::MAX);
        heavy[1].weight = Some(u64::MAX);
        let set = DiskSet::open(&heavy).unwrap();
        assert!(set.place_among("h/a", 0b10) == Some(1));
        assert_eq!(set.place_among("h/a", 0), None);
        drop(set);
        // A path that cannot be a directory.
        let file = d[1].0.join("file");
        fs::create_dir_all(&d[1].0).unwrap();
        fs::write(&file, b"x").unwrap();
        assert!(DiskSet::open(&[DiskSpec::new(file, 1 << 20)]).is_err());
    }

    #[test]
    fn weights_default_to_capacity() {
        let spec = DiskSpec::new("/x", 7);
        assert_eq!(spec.effective_weight(), 7);
        let d = dirs(2, "md-cap");
        let mut s = specs(&d, 1 << 20);
        s[1].max_bytes = 3 << 20;
        let set = DiskSet::open(&s).unwrap();
        assert_eq!(set.disks()[0].weight(), 1 << 20);
        assert_eq!(set.disks()[1].weight(), 3 << 20);
        assert_eq!(set.disks()[1].path(), d[1].0.as_path());
        let on_second = (0..10_000)
            .filter(|i| set.place(&format!("h/{i}")) == 1)
            .count();
        assert!((7_200..7_800).contains(&on_second), "{on_second}");
    }

    /// Breaks the disk at `dir`: its segments directory becomes a file, so
    /// opening a segment, starting one or opening the store fails with an
    /// I/O error (not a missing file). An append to a segment already open
    /// still succeeds, as it would on a disk failing under the page cache.
    fn break_disk(dir: &Path) {
        fs::rename(dir.join("segments"), dir.join("segments.ok")).unwrap();
        fs::write(dir.join("segments"), b"broken").unwrap();
    }

    fn repair_disk(dir: &Path) {
        fs::remove_file(dir.join("segments")).unwrap();
        fs::rename(dir.join("segments.ok"), dir.join("segments")).unwrap();
    }

    fn strict() -> HealthPolicy {
        HealthPolicy {
            max_errors: 3,
            window: std::time::Duration::from_secs(60),
        }
    }

    fn sample(set: &DiskSet, series: &str) -> u64 {
        let mut out = String::new();
        set.render_metrics(&mut out, "cachet");
        let prefix = format!("{series} ");
        out.lines()
            .find_map(|l| l.strip_prefix(&prefix))
            .unwrap_or_else(|| panic!("no {series} in\n{out}"))
            .parse()
            .unwrap()
    }

    #[test]
    fn failing_reads_exclude_a_disk_and_its_objects_become_misses() {
        let d = dirs(4, "md-fail");
        let set = DiskSet::open_with_policy(&specs(&d, 1 << 20), strict()).unwrap();
        let e = entry("t", "v");
        let keys: Vec<Key> = (0..400).map(|i| k(&format!("h/{i}"))).collect();
        for key in &keys {
            assert!(set.put(key, &e).unwrap());
        }
        let on = |disk: usize| -> Vec<&Key> {
            keys.iter().filter(|key| set.place(key) == disk).collect()
        };
        let (lost, kept) = (on(2), [on(0), on(1), on(3)].concat());
        assert!(lost.len() > 10);
        break_disk(&d[2].0);
        // Each failed read is a miss; the third excludes the disk.
        for key in &lost[..2] {
            assert!(set.get(key).is_none());
            assert!(set.health().is_eligible(2));
        }
        assert!(set.get(lost[2]).is_none());
        assert_eq!(set.eligible(), 0b1011);
        assert_eq!(set.health().disk(2).errors(Op::Read), 3);
        let reason = set.health().reason(2).unwrap();
        assert!(
            reason.contains("3 I/O errors") && reason.contains("read"),
            "{reason}"
        );
        // The disk's other objects are misses without touching it, and the
        // front forgot them.
        for key in &lost[3..] {
            assert!(set.disk_of(key).is_none());
            assert!(set.get(key).is_none() && !set.contains(key));
        }
        assert_eq!(set.health().disk(2).errors_total(), 3);
        // The other disks serve as before.
        for key in &kept {
            assert_eq!(set.get(key).unwrap().variants[0].body, "v");
        }
        assert_eq!(set.len(), kept.len());
        assert_eq!(set.front_len(), kept.len());
        assert_eq!(set.capacity(), 3 << 20);
        // New objects avoid the disk, each where a set without it puts it.
        for key in &lost {
            assert!(set.put(key, &e).unwrap());
            let disk = set.disk_of(key).unwrap();
            assert_ne!(disk, 2);
            assert_eq!(Some(disk), set.place_among(key, 0b1011));
        }
        for key in &kept {
            assert_eq!(set.place_among(key, set.eligible()), Some(set.place(key)));
        }
        // Removals and purges no longer touch it.
        assert!(set.remove(lost[0]));
        assert_eq!(set.purge_tag("t"), keys.len() - 1);
        assert!(set.compact().is_ok());
        assert_eq!(set.health().disk(2).errors_total(), 3);
        // The marker keeps it out across a restart.
        let marker = fs::read_to_string(d[2].0.join(EXCLUDED_MARKER)).unwrap();
        assert!(marker.contains("3 I/O errors"), "{marker}");
        assert_eq!(sample(&set, "cachet_disks_eligible"), 3);
        let label = format!("disk=\"2\",path=\"{}\"", d[2].0.display());
        assert_eq!(sample(&set, &format!("cachet_disk_excluded{{{label}}}")), 1);
        assert_eq!(
            sample(
                &set,
                &format!("cachet_disk_errors_total{{{label},op=\"read\"}}")
            ),
            3
        );
        assert_eq!(
            sample(&set, &format!("cachet_disk_store_objects{{{label}}}")),
            0
        );
        let statuses = set.statuses();
        assert_eq!(statuses[2].state, "excluded");
        assert_eq!(statuses[2].errors, 3);
        assert!(
            statuses[2]
                .last_error
                .as_deref()
                .unwrap()
                .starts_with("read: ")
        );
        assert_eq!(statuses[0].state, "ok");
        assert_eq!(statuses[0].capacity, 1 << 20);
        repair_disk(&d[2].0);
    }

    #[test]
    fn an_excluded_disk_stays_out_across_a_restart_and_comes_back_empty() {
        let d = dirs(3, "md-include");
        let e = entry("t", "old");
        let keys: Vec<Key> = (0..90).map(|i| k(&format!("h/{i}"))).collect();
        {
            let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
            for key in &keys {
                assert!(set.put(key, &e).unwrap());
            }
            assert!(set.exclude(1, "maintenance".into()));
            assert!(!set.exclude(1, "again".into()));
            assert!(!set.exclude(9, "no such disk".into()));
            // Replaced while the disk is out: its copies there go stale.
            for key in &keys {
                assert!(set.put(key, &entry("t", "new")).unwrap());
            }
            set.shutdown().unwrap();
        }
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        assert_eq!(set.eligible(), 0b101);
        assert!(set.disks()[1].store().is_none());
        assert_eq!(
            set.health().reason(1).as_deref(),
            Some("excluded before the restart: maintenance")
        );
        // The stale copies were not loaded.
        for key in &keys {
            assert_eq!(set.get(key).unwrap().variants[0].body, "new");
            assert_ne!(set.disk_of(key), Some(1));
        }
        assert!(set.include(1).unwrap());
        assert!(!set.include(1).unwrap());
        assert!(set.include(3).is_err());
        assert_eq!(set.eligible(), 0b111);
        assert!(!d[1].0.join(EXCLUDED_MARKER).exists());
        assert!(set.disks()[1].store().as_ref().unwrap().is_empty());
        assert_eq!(set.health().disk(1).inclusions(), 1);
        // Objects stay where they are until written again, then move back.
        let back: Vec<&Key> = keys.iter().filter(|key| set.place(key) == 1).collect();
        assert!(!back.is_empty());
        for key in &back {
            assert!(set.put(key, &entry("t", "newer")).unwrap());
            assert_eq!(set.disk_of(key), Some(1));
        }
        assert_eq!(set.len(), keys.len());
        set.shutdown().unwrap();
        drop(set);
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        assert_eq!(set.eligible(), 0b111);
        assert_eq!(set.len(), keys.len());
        for key in &back {
            assert_eq!(set.get(key).unwrap().variants[0].body, "newer");
        }
    }

    #[test]
    fn a_disk_that_fails_to_open_starts_excluded() {
        let d = dirs(2, "md-open");
        fs::create_dir_all(&d[1].0).unwrap();
        fs::write(d[1].0.join("segments"), b"broken").unwrap();
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        assert_eq!(set.eligible(), 0b01);
        assert_eq!(set.health().disk(1).errors(Op::Open), 1);
        assert!(
            set.health()
                .reason(1)
                .unwrap()
                .starts_with("cannot open its store: ")
        );
        for i in 0..20 {
            let key = k(&format!("h/{i}"));
            assert!(set.put(&key, &entry("t", "x")).unwrap());
            assert_eq!(set.disk_of(&key), Some(0));
        }
        // Including it fails while it is broken, and it stays out.
        assert!(set.include(1).is_err());
        assert_eq!(set.eligible(), 0b01);
        assert_eq!(set.health().disk(1).errors(Op::Open), 2);
        assert!(d[1].0.join(EXCLUDED_MARKER).exists());
        fs::remove_file(d[1].0.join("segments")).unwrap();
        assert!(set.include(1).unwrap());
        assert_eq!(set.eligible(), 0b11);
        assert!(set.disks()[1].store().as_ref().unwrap().is_empty());
    }

    #[test]
    fn write_remove_and_compaction_errors_count() {
        let d = dirs(1, "md-write");
        // One frame per segment, so every append starts a segment.
        let set = DiskSet::open_with(&specs(&d, 1 << 20), 1).unwrap();
        let e = entry("t", "x");
        for i in 0..6 {
            assert!(set.put(&k(&format!("h/{i}")), &e).unwrap());
        }
        for i in 0..4 {
            assert!(set.remove(&format!("h/{i}")));
        }
        break_disk(&d[0].0);
        assert!(set.put(&k("h/new"), &e).is_err());
        assert_eq!(set.health().disk(0).errors(Op::Write), 1);
        // The tombstone cannot be written, but the entry is gone.
        assert!(set.remove("h/4"));
        assert!(!set.contains("h/4"));
        assert_eq!(set.health().disk(0).errors(Op::Remove), 1);
        assert!(set.health().is_eligible(0));
        repair_disk(&d[0].0);

        // A compaction that cannot read a live record stops with an error.
        let d = dirs(1, "md-compact");
        let set = DiskSet::open_with(&specs(&d, 1 << 20), 1024).unwrap();
        for i in 0..40 {
            assert!(set.put(&k(&format!("h/{i}")), &e).unwrap());
        }
        // Replace all but h/0, so the oldest segment is mostly dead.
        for i in 1..40 {
            assert!(set.put(&k(&format!("h/{i}")), &e).unwrap());
        }
        break_disk(&d[0].0);
        assert!(set.compact().is_err());
        assert_eq!(set.health().disk(0).errors(Op::Compact), 1);
        repair_disk(&d[0].0);
        // The record was left where it was.
        assert!(set.get("h/0").is_some());
        assert!(set.compact().unwrap());
        assert!(set.get("h/0").is_some());
    }

    #[test]
    fn with_every_disk_out_writes_are_skipped_and_reads_miss() {
        let d = dirs(2, "md-none");
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        assert!(set.put(&k("h/a"), &entry("t", "x")).unwrap());
        assert!(set.exclude(0, "x".into()) && set.exclude(1, "y".into()));
        assert_eq!(set.eligible(), 0);
        assert!(set.get("h/a").is_none());
        assert!(!set.put(&k("h/b"), &entry("t", "x")).unwrap());
        assert!(!set.remove("h/a"));
        assert_eq!(set.purge_tag("t"), 0);
        assert!(!set.compact().unwrap());
        assert!(set.shutdown().is_ok());
        assert!(set.is_empty() && set.front_len() == 0 && set.capacity() == 0);
        assert!(set.warm());
        assert_eq!(
            set.statuses()
                .iter()
                .filter(|s| s.state == "excluded")
                .count(),
            2
        );
    }

    #[test]
    fn finds_disks_by_position_or_path() {
        let d = dirs(2, "md-find");
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        let by = |body: String| set.find(&DiskRef::parse(body.as_bytes()).unwrap());
        assert_eq!(by(r#"{"disk": 1}"#.into()), Ok(1));
        assert!(
            by(r#"{"disk": 2}"#.into())
                .unwrap_err()
                .contains("no disk 2")
        );
        assert_eq!(by(format!(r#"{{"path": "{}/"}}"#, d[1].0.display())), Ok(1));
        assert!(by(r#"{"path": "/nowhere"}"#.into()).is_err());
        assert!(
            set.find(&DiskRef {
                disk: None,
                path: None
            })
            .is_err()
        );
        assert_eq!(set.disks()[0].max_bytes(), 1 << 20);
    }
}
