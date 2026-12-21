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
//! All methods block; async callers run them on the blocking pool.

use std::collections::HashMap;
use std::collections::hash_map::Entry as MapEntry;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::segment::{MAX_SEGMENT, SegmentStore};
use crate::object::{Entry, Key};

pub mod place;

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
    store: SegmentStore,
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

    /// Its segment store.
    pub fn store(&self) -> &SegmentStore {
        &self.store
    }
}

/// Several segment stores behind one index front.
pub struct DiskSet {
    disks: Vec<Disk>,
    placement: Placement,
    front: Vec<Mutex<HashMap<Key, u8>>>,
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

fn invalid(msg: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}

impl DiskSet {
    /// Opens a segment store in each spec's directory, creating it if
    /// needed, and builds the front from their indexes. The disks keep the
    /// order given; their positions are their ids.
    pub fn open(specs: &[DiskSpec]) -> io::Result<Self> {
        Self::open_inner(specs, |spec| SegmentStore::open(&spec.path, spec.max_bytes))
    }

    /// As [`DiskSet::open`] with a given segment size, for tests.
    pub fn open_with(specs: &[DiskSpec], segment_bytes: u64) -> io::Result<Self> {
        Self::open_inner(specs, |spec| {
            SegmentStore::open_with(&spec.path, spec.max_bytes, segment_bytes.min(MAX_SEGMENT))
        })
    }

    fn open_inner(
        specs: &[DiskSpec],
        open: impl Fn(&DiskSpec) -> io::Result<SegmentStore>,
    ) -> io::Result<Self> {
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
        let mut disks = Vec::with_capacity(specs.len());
        let mut members = Vec::with_capacity(specs.len());
        for (spec, &seed) in specs.iter().zip(&seeds) {
            let store = open(spec)?;
            store.track_dropped_keys();
            let weight = spec.effective_weight();
            members.push(Member { seed, weight });
            disks.push(Disk {
                path: spec.path.clone(),
                weight,
                store,
            });
        }
        let set = DiskSet {
            disks,
            placement: Placement::new(members),
            front: (0..FRONT_SHARDS)
                .map(|_| Mutex::new(HashMap::new()))
                .collect(),
        };
        set.build_front();
        Ok(set)
    }

    /// Fills the front from the stores' indexes, settling keys found on
    /// two disks.
    fn build_front(&self) {
        let mut duplicates: Vec<(usize, Key)> = Vec::new();
        for (d, disk) in self.disks.iter().enumerate() {
            for key in disk.store.keys() {
                let mut shard = self.shard(&key);
                match shard.entry(key) {
                    MapEntry::Vacant(v) => {
                        v.insert(d as u8);
                    }
                    MapEntry::Occupied(mut o) => {
                        let first = usize::from(*o.get());
                        let loser = if self.place(o.key()) == d {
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
            self.disks[d].store.remove(&key);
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

    /// The disk a write of `key` goes to, by weighted rendezvous hashing
    /// over every disk.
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

    /// Forgets the keys disk `d` dropped on its own, where the front still
    /// has them on `d` and the store has not been given them again.
    fn sync_dropped(&self, d: usize) {
        let store = &self.disks[d].store;
        for key in store.take_dropped_keys() {
            let mut shard = self.shard(&key);
            if shard.get(&key) == Some(&(d as u8)) && !store.contains(&key) {
                shard.remove(&key);
            }
        }
    }

    /// Writes an entry to its placed disk and syncs it. Returns false if it
    /// was too large to keep.
    pub fn put(&self, key: &Key, entry: &Entry) -> io::Result<bool> {
        Ok(self.put_many(std::iter::once((key.clone(), entry)))? == 1)
    }

    /// Writes entries to their placed disks with one sync per disk. Returns
    /// how many were kept; one too large to keep is skipped. Every disk's
    /// batch is attempted; the first error is returned after.
    pub fn put_many<'e>(
        &self,
        entries: impl IntoIterator<Item = (Key, &'e Entry)>,
    ) -> io::Result<usize> {
        let mut batches: Vec<Vec<(Key, &'e Entry)>> =
            (0..self.disks.len()).map(|_| Vec::new()).collect();
        for (key, entry) in entries {
            batches[self.place(&key)].push((key, entry));
        }
        let mut kept = 0;
        let mut first_error = None;
        for (d, batch) in batches.into_iter().enumerate() {
            if batch.is_empty() {
                continue;
            }
            let keys: Vec<Key> = batch.iter().map(|(k, _)| k.clone()).collect();
            let store = &self.disks[d].store;
            match store.put_many(batch) {
                Ok(n) => kept += n,
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
            // A failed batch may still have written some of its keys; the
            // store's index says which.
            for key in keys {
                if !store.contains(&key) {
                    continue;
                }
                let previous = self.shard(&key).insert(key.clone(), d as u8);
                if let Some(old) = previous.map(usize::from).filter(|&old| old != d) {
                    self.disks[old].store.remove(&key);
                }
            }
            self.sync_dropped(d);
        }
        match first_error {
            Some(e) => Err(e),
            None => Ok(kept),
        }
    }

    /// Reads an entry from the disk the front names. A record that is gone
    /// or fails its checks is forgotten.
    pub fn get(&self, key: &str) -> Option<Entry> {
        let d = self.disk_of(key)?;
        let found = self.disks[d].store.get(key);
        if found.is_none() {
            self.sync_dropped(d);
            let mut shard = self.shard(key);
            if shard.get(key) == Some(&(d as u8)) && !self.disks[d].store.contains(key) {
                shard.remove(key);
            }
        }
        found
    }

    /// Removes an entry from every disk that holds it, with a tombstone on
    /// each.
    pub fn remove(&self, key: &str) -> bool {
        self.shard(key).remove(key);
        let mut removed = false;
        for disk in &self.disks {
            removed |= disk.store.remove(key);
        }
        removed
    }

    /// Removes every entry carrying surrogate key `tag`, on every disk.
    pub fn purge_tag(&self, tag: &str) -> usize {
        let mut keys: Vec<Key> = self
            .disks
            .iter()
            .flat_map(|disk| disk.store.tagged(tag))
            .collect();
        keys.sort_unstable();
        keys.dedup();
        keys.iter().filter(|k| self.remove(k)).count()
    }

    /// Compacts each disk's oldest segment where it is due
    /// ([`SegmentStore::compact`]). Returns whether any disk compacted.
    /// Every disk is attempted; the first error is returned after.
    pub fn compact(&self) -> io::Result<bool> {
        let mut any = false;
        let mut first_error = None;
        for (d, disk) in self.disks.iter().enumerate() {
            match disk.store.compact() {
                Ok(done) => any |= done,
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
            self.sync_dropped(d);
        }
        match first_error {
            Some(e) => Err(e),
            None => Ok(any),
        }
    }

    /// Writes every disk's index snapshot, for a warm restart. Every disk
    /// is attempted; the first error is returned after.
    pub fn shutdown(&self) -> io::Result<()> {
        let mut first_error = None;
        for disk in &self.disks {
            if let Err(e) = disk.store.shutdown() {
                first_error.get_or_insert(e);
            }
        }
        first_error.map_or(Ok(()), Err)
    }

    /// Whether a disk holds `key`.
    pub fn contains(&self, key: &str) -> bool {
        self.disk_of(key)
            .is_some_and(|d| self.disks[d].store.contains(key))
    }

    /// Whether every disk loaded its snapshot on the last start.
    pub fn warm(&self) -> bool {
        self.disks.iter().all(|d| d.store.warm)
    }

    /// Bytes of live records on all disks.
    pub fn bytes(&self) -> u64 {
        self.disks.iter().map(|d| d.store.bytes()).sum()
    }

    /// The segments' total size on all disks.
    pub fn disk_bytes(&self) -> u64 {
        self.disks.iter().map(|d| d.store.disk_bytes()).sum()
    }

    /// The disks' total capacity.
    pub fn capacity(&self) -> u64 {
        self.disks.iter().map(|d| d.store.capacity()).sum()
    }

    /// Objects on all disks.
    pub fn len(&self) -> usize {
        self.disks.iter().map(|d| d.store.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.disks.iter().all(|d| d.store.is_empty())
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
        let mut counts = [0usize; 4];
        let n = 60_000;
        for i in 0..n {
            counts[set.place(&format!("h/object-{i}"))] += 1;
        }
        // Weights 1:1:1:3, so a sixth, a sixth, a sixth and a half.
        for (i, want) in [n / 6, n / 6, n / 6, n / 2].into_iter().enumerate() {
            let off = counts[i].abs_diff(want) as f64 / want as f64;
            assert!(off < 0.03, "disk {i}: {} of {want}", counts[i]);
        }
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
            assert!(set.disks()[disk].store().contains(key));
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
        for i in 0..40 {
            let e = if i % 2 == 0 { &red } else { &blue };
            assert!(set.put(&k(&format!("h/{i}")), e).unwrap());
        }
        assert!(
            set.disks()
                .iter()
                .all(|disk| !disk.store().tagged("red").is_empty())
        );
        assert_eq!(set.purge_tag("red"), 20);
        assert_eq!(set.purge_tag("red"), 0);
        assert_eq!(set.len(), 20);
        assert_eq!(set.front_len(), 20);
        assert!(set.contains("h/1") && !set.contains("h/0"));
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
        assert!(set.disks()[2].store().is_empty());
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
            assert!(!set.disks()[old].store().contains(key));
            assert_eq!(set.get(key).unwrap().variants[0].body, "v2");
        }
        assert_eq!(set.len(), 90);
        assert_eq!(set.disks()[2].store().len(), moved.len());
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
        assert!(!set.disks()[1].store().contains(&a));
        assert!(!set.disks()[0].store().contains(&b));
        // The losing copies got tombstones: a restart does not revive them.
        drop(set);
        let set = DiskSet::open(&specs(&d, 1 << 20)).unwrap();
        assert_eq!(set.disks()[0].store().len(), 1);
        assert_eq!(set.disks()[1].store().len(), 1);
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
        assert_eq!(err(&[]), io::ErrorKind::InvalidInput);
        let mut zero = specs(&d, 1 << 20);
        zero[1].max_bytes = 0;
        assert_eq!(err(&zero), io::ErrorKind::InvalidInput);
        let mut unweighted = specs(&d, 1 << 20);
        unweighted[0].weight = Some(0);
        assert_eq!(err(&unweighted), io::ErrorKind::InvalidInput);
        let twice = vec![
            DiskSpec::new(d[0].0.clone(), 1 << 20),
            DiskSpec::new(d[0].0.join("."), 1 << 20),
        ];
        assert_eq!(err(&twice), io::ErrorKind::InvalidInput);
        let many: Vec<DiskSpec> = (0..=MAX_DISKS)
            .map(|i| DiskSpec::new(d[0].0.join(i.to_string()), 1 << 20))
            .collect();
        assert_eq!(err(&many), io::ErrorKind::InvalidInput);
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
}
