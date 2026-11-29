//! The memory tier: a sharded cache with a byte budget, evicting by the
//! policy config names ([`PolicyKind`], S3-FIFO by default).
//!
//! Each shard holds one [`Eviction`] policy, which holds the shard's
//! entries with their keys, and its surrogate key index, behind a
//! read-write lock, so a lookup is one hash lookup. A hit takes
//! the shared lock: S3-FIFO and SIEVE count it there through atomics and
//! never reorder anything. W-TinyLFU moves the object and counts it in its
//! sketch, which needs the exclusive lock, so its hits are queued in a
//! small per-shard buffer instead and replayed in a batch: when the buffer
//! fills, and before every insert or removal on the shard, so the policy
//! sees reads before the writes that follow them. The buffer is lossy: a
//! reader that finds it busy drops its read rather than wait, as a busy
//! cache may, and the counts it feeds are estimates anyway.
//!
//! [`MemoryStore::set_policy`] switches every shard to another policy
//! while the store serves: one shard at a time, under that shard's
//! exclusive lock, its objects handed to the new policy least valuable
//! first, so nothing is dropped and no request waits for more than one
//! shard's rebuild.

use std::collections::hash_map::RandomState;
use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;
use std::sync::{
    Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard, TryLockError,
};

use super::evict::{self, Eviction, Inserted, PolicyKind, Read};
use crate::object::{Entry, Key};

/// Hits a shard queues for a policy that counts them exclusively, before
/// they are replayed.
const READ_BUFFER: usize = 64;

/// A shard's policy, holding its entries: one hash lookup per hit.
type Policy = Box<dyn Eviction<Key, Arc<Entry>, str>>;

struct Shard {
    policy: Policy,
    tags: HashMap<Arc<str>, HashSet<Key>>,
    /// Objects an insert evicted, kept between inserts to save allocating.
    gone: Vec<(Key, Arc<Entry>)>,
}

struct Cell {
    shard: RwLock<Shard>,
    /// Hits waiting for [`Eviction::read_exclusive`].
    reads: Mutex<Vec<Key>>,
}

/// What an insert did.
#[derive(Debug, Default)]
pub struct InsertOutcome {
    /// False when the object was too large to hold at all. A W-TinyLFU
    /// store can refuse an object that is not (it lost its admission duel
    /// at once): it is then `stored`, and among the `evicted`, as it would
    /// be if it had been pushed out by the next insert.
    pub stored: bool,
    /// Entries pushed out to make room, for the caller to demote or drop.
    pub evicted: Vec<(Key, Arc<Entry>)>,
}

pub struct MemoryStore {
    cells: Box<[Cell]>,
    hasher: RandomState,
    max_object: usize,
}

fn read(lock: &RwLock<Shard>) -> RwLockReadGuard<'_, Shard> {
    // A panic elsewhere cannot leave a shard half-updated in a way that
    // matters more than losing the cache, so poisoning is ignored.
    lock.read().unwrap_or_else(PoisonError::into_inner)
}

fn write(lock: &RwLock<Shard>) -> RwLockWriteGuard<'_, Shard> {
    lock.write().unwrap_or_else(PoisonError::into_inner)
}

fn lock(reads: &Mutex<Vec<Key>>) -> MutexGuard<'_, Vec<Key>> {
    reads.lock().unwrap_or_else(PoisonError::into_inner)
}

impl MemoryStore {
    /// `capacity` bytes spread over `shards` shards, evicting by S3-FIFO.
    /// Objects larger than `max_object` or a shard's capacity are refused.
    pub fn new(capacity: usize, shards: usize, max_object: usize) -> Self {
        Self::with_policy(capacity, shards, max_object, PolicyKind::default())
    }

    /// [`MemoryStore::new`] evicting by `policy`.
    pub fn with_policy(
        capacity: usize,
        shards: usize,
        max_object: usize,
        policy: PolicyKind,
    ) -> Self {
        let shards = shards.max(1);
        let per_shard = capacity / shards;
        let cells = (0..shards)
            .map(|_| Cell {
                shard: RwLock::new(Shard {
                    policy: policy.build(per_shard as u64),
                    tags: HashMap::new(),
                    gone: Vec::new(),
                }),
                reads: Mutex::new(Vec::new()),
            })
            .collect();
        MemoryStore {
            cells,
            hasher: RandomState::new(),
            max_object: max_object.min(per_shard),
        }
    }

    fn locate(&self, key: &str) -> &Cell {
        let hash = self.hasher.hash_one(key);
        &self.cells[(hash % self.cells.len() as u64) as usize]
    }

    /// The policy the store evicts by.
    pub fn policy(&self) -> PolicyKind {
        read(&self.cells[0].shard).policy.kind()
    }

    /// Switches every shard to `policy` while the store serves, one shard
    /// at a time. Every object is kept; read counts start again. Returns
    /// any entries the new policy would not hold (none, while every shard
    /// is within its budget).
    pub fn set_policy(&self, policy: PolicyKind) -> Vec<(Key, Arc<Entry>)> {
        let mut out = Vec::new();
        for cell in &self.cells {
            let mut shard = write(&cell.shard);
            if shard.policy.kind() == policy {
                continue;
            }
            // Reads queued for the old policy mean nothing to the new one.
            lock(&cell.reads).clear();
            let mut gone = Vec::new();
            evict::rebuild(&mut shard.policy, policy, &mut |k, e, _| gone.push((k, e)));
            shard.drop_evicted(&mut gone, &mut out);
        }
        out
    }

    /// Looks up an entry and counts the read.
    pub fn get(&self, key: &str) -> Option<Arc<Entry>> {
        let cell = self.locate(key);
        let shard = read(&cell.shard);
        match shard.policy.read(key) {
            Read::Miss => None,
            Read::Counted(entry) => Some(entry.clone()),
            Read::Deferred(key, entry) => {
                let (key, entry) = (key.clone(), entry.clone());
                drop(shard);
                cell.queue_read(key);
                Some(entry)
            }
        }
    }

    /// Looks up an entry without counting the read.
    pub(crate) fn peek(&self, key: &str) -> Option<Arc<Entry>> {
        read(&self.locate(key).shard).policy.peek(key).cloned()
    }

    /// Inserts or replaces an entry, evicting as needed.
    pub fn insert(&self, key: Key, entry: Arc<Entry>) -> InsertOutcome {
        let size = entry.size();
        if size > self.max_object {
            return InsertOutcome::default();
        }
        let cell = self.locate(&key);
        let mut shard = write(&cell.shard);
        shard.replay(&cell.reads);
        shard.put(key, entry, size)
    }

    /// Removes an entry. Removed entries do not count as evicted (S3-FIFO
    /// does not remember them in its ghost queue).
    pub fn remove(&self, key: &str) -> Option<Arc<Entry>> {
        let cell = self.locate(key);
        let mut shard = write(&cell.shard);
        shard.replay(&cell.reads);
        let (key, entry, _) = shard.policy.remove(key)?;
        shard.unindex(&key, &entry);
        Some(entry)
    }

    /// Removes every entry carrying surrogate key `tag`.
    pub(crate) fn purge_tag(&self, tag: &str) -> Vec<(Key, Arc<Entry>)> {
        let mut out = Vec::new();
        for cell in &self.cells {
            let mut shard = write(&cell.shard);
            let Some(keys) = shard.tags.remove(tag) else {
                continue;
            };
            shard.replay(&cell.reads);
            for key in keys {
                if let Some((key, entry, _)) = shard.policy.remove(&key) {
                    shard.unindex(&key, &entry);
                    out.push((key, entry));
                }
            }
        }
        out
    }

    /// Number of distinct surrogate keys indexed.
    pub fn tag_count(&self) -> usize {
        let mut tags = HashSet::new();
        for cell in &self.cells {
            tags.extend(read(&cell.shard).tags.keys().cloned());
        }
        tags.len()
    }

    /// Bytes currently charged across all shards.
    pub fn bytes(&self) -> usize {
        self.cells
            .iter()
            .map(|c| read(&c.shard).policy.bytes() as usize)
            .sum()
    }

    pub fn len(&self) -> usize {
        self.cells.iter().map(|c| read(&c.shard).policy.len()).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The largest entry this store accepts.
    pub fn max_object_bytes(&self) -> usize {
        self.max_object
    }

    pub fn capacity(&self) -> usize {
        self.cells
            .iter()
            .map(|c| read(&c.shard).policy.capacity() as usize)
            .sum()
    }

    /// Every key, for tests and diagnostics.
    pub fn keys(&self) -> Vec<Key> {
        self.cells
            .iter()
            .flat_map(|c| {
                let shard = read(&c.shard);
                shard
                    .policy
                    .order()
                    .into_iter()
                    .map(|(k, _)| k)
                    .collect::<Vec<_>>()
            })
            .collect()
    }
}

impl Cell {
    /// Queues a hit for the policy, replaying the batch once it is full.
    fn queue_read(&self, key: Key) {
        let mut reads = match self.reads.try_lock() {
            Ok(reads) => reads,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => return,
        };
        reads.push(key);
        if reads.len() < READ_BUFFER {
            return;
        }
        let batch = std::mem::replace(&mut *reads, Vec::with_capacity(READ_BUFFER));
        // An insert holds the shard and then takes the buffer, so the
        // buffer is let go before the shard is taken.
        drop(reads);
        let mut shard = write(&self.shard);
        for key in &batch {
            shard.policy.read_exclusive(key);
        }
    }
}

impl Shard {
    /// Hands the policy the hits queued for it.
    fn replay(&mut self, reads: &Mutex<Vec<Key>>) {
        let mut reads = lock(reads);
        for key in reads.drain(..) {
            self.policy.read_exclusive(&key);
        }
    }

    fn put(&mut self, key: Key, entry: Arc<Entry>, size: usize) -> InsertOutcome {
        if let Some(old) = self.policy.peek(&key).cloned() {
            self.unindex(&key, &old);
        }
        self.index(&key, &entry);
        let mut gone = std::mem::take(&mut self.gone);
        let did = self
            .policy
            .insert(key.clone(), entry.clone(), size as u64, &mut |k, e, _| {
                gone.push((k, e))
            });
        if did == Inserted::TooLarge {
            // The store's max_object fits a shard, so only a shard whose
            // budget shrank below it gets here. The policy holds the key no
            // longer, and dropping it is not an eviction.
            gone.retain(|(k, _)| *k != key);
            self.unindex(&key, &entry);
        }
        let mut evicted = Vec::with_capacity(gone.len());
        self.drop_evicted(&mut gone, &mut evicted);
        self.gone = gone;
        InsertOutcome {
            stored: did != Inserted::TooLarge,
            evicted,
        }
    }

    /// Unindexes the entries the policy evicted.
    fn drop_evicted(
        &mut self,
        gone: &mut Vec<(Key, Arc<Entry>)>,
        out: &mut Vec<(Key, Arc<Entry>)>,
    ) {
        for (key, entry) in gone.drain(..) {
            self.unindex(&key, &entry);
            out.push((key, entry));
        }
    }

    fn index(&mut self, key: &Key, entry: &Entry) {
        for tag in entry.tags() {
            self.tags.entry(tag).or_default().insert(key.clone());
        }
    }

    fn unindex(&mut self, key: &Key, entry: &Entry) {
        for tag in entry.tags() {
            if let Some(keys) = self.tags.get_mut(&tag) {
                keys.remove(key);
                if keys.is_empty() {
                    self.tags.remove(&tag);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use bytes::Bytes;
    use http::{HeaderMap, HeaderValue, StatusCode};

    use super::*;
    use crate::object::CachedObject;
    use crate::policy::Freshness;

    fn tagged(body_len: usize, tags: &str) -> Arc<Entry> {
        let f = Freshness {
            lifetime: Duration::from_secs(60),
            corrected_initial_age: Duration::ZERO,
            response_time: SystemTime::UNIX_EPOCH,
        };
        let mut headers = HeaderMap::new();
        if !tags.is_empty() {
            headers.insert("surrogate-key", HeaderValue::from_str(tags).unwrap());
        }
        let obj = CachedObject::new(
            StatusCode::OK,
            headers,
            Bytes::from(vec![b'x'; body_len]),
            f,
            &HeaderMap::new(),
        );
        Arc::new(Entry::single(Arc::new(obj)))
    }

    fn entry(body_len: usize) -> Arc<Entry> {
        tagged(body_len, "")
    }

    fn key(s: &str) -> Key {
        Key::from(s)
    }

    /// The store's own account of itself: what each policy holds is what
    /// the entries are, at their sizes, and the tag index names only them.
    fn check(store: &MemoryStore) {
        let mut bytes = 0;
        for cell in &store.cells {
            let shard = read(&cell.shard);
            let order = shard.policy.order();
            assert_eq!(order.len(), shard.policy.len());
            for (k, size) in order {
                assert_eq!(shard.policy.peek(&k).unwrap().size() as u64, size, "{k}");
                bytes += size as usize;
            }
            assert!(shard.policy.bytes() <= shard.policy.capacity());
            for (tag, keys) in &shard.tags {
                for k in keys {
                    assert!(shard.policy.peek(k).unwrap().tags().contains(tag));
                }
            }
        }
        assert_eq!(bytes, store.bytes());
    }

    #[test]
    fn insert_get_remove() {
        for policy in PolicyKind::ALL {
            let store = MemoryStore::with_policy(1 << 20, 4, 1 << 16, policy);
            assert_eq!(store.policy(), policy);
            assert!(store.is_empty());
            let e = entry(100);
            let size = e.size();
            assert!(store.insert(key("a"), e).stored);
            assert_eq!(store.len(), 1);
            assert_eq!(store.bytes(), size);
            assert!(store.get("a").is_some());
            assert!(store.peek("a").is_some());
            assert!(store.get("b").is_none());
            assert!(store.remove("a").is_some());
            assert!(store.remove("a").is_none());
            assert_eq!(store.bytes(), 0);
            assert_eq!(store.capacity(), 1 << 20);
            check(&store);
        }
    }

    #[test]
    fn the_default_is_s3fifo() {
        assert_eq!(
            MemoryStore::new(1 << 20, 2, 1 << 10).policy(),
            PolicyKind::S3Fifo
        );
    }

    #[test]
    fn oversized_objects_are_refused() {
        for policy in PolicyKind::ALL {
            let store = MemoryStore::with_policy(10_000, 1, 1_000, policy);
            let out = store.insert(key("big"), entry(2_000));
            assert!(!out.stored);
            assert!(store.is_empty());
            // max_object is clamped to a shard's capacity.
            let store = MemoryStore::with_policy(4_000, 4, 1 << 20, policy);
            assert!(!store.insert(key("big"), entry(2_000)).stored);
        }
    }

    #[test]
    fn replacing_updates_bytes_and_tags() {
        for policy in PolicyKind::ALL {
            let store = MemoryStore::with_policy(1 << 20, 1, 1 << 16, policy);
            store.insert(key("a"), tagged(100, "old both"));
            store.get("a");
            let bigger = tagged(500, "new both");
            let size = bigger.size();
            store.insert(key("a"), bigger);
            assert_eq!(store.bytes(), size);
            assert_eq!(store.len(), 1);
            assert_eq!(store.tag_count(), 2);
            assert!(store.purge_tag("old").is_empty());
            assert_eq!(store.purge_tag("new").len(), 1);
            assert!(store.is_empty());
            assert_eq!(store.tag_count(), 0);
            check(&store);
        }
    }

    #[test]
    fn purge_by_tag_across_shards() {
        for policy in PolicyKind::ALL {
            let store = MemoryStore::with_policy(1 << 20, 8, 1 << 16, policy);
            for i in 0..40 {
                let tags = if i % 2 == 0 { "even all" } else { "odd all" };
                store.insert(key(&format!("k{i}")), tagged(10, tags));
            }
            assert_eq!(store.tag_count(), 3);
            assert_eq!(store.purge_tag("even").len(), 20);
            assert_eq!(store.len(), 20);
            assert!(store.get("k1").is_some() && store.get("k2").is_none());
            check(&store);
            assert_eq!(store.purge_tag("all").len(), 20);
            assert!(store.is_empty());
            assert_eq!(store.bytes(), 0);
        }
    }

    #[test]
    fn byte_budget_is_never_exceeded() {
        for policy in PolicyKind::ALL {
            let store = MemoryStore::with_policy(20_000, 1, 5_000, policy);
            for i in 0..500 {
                let out = store.insert(key(&format!("k{i}")), entry(100 + (i * 37) % 1_500));
                assert!(out.stored);
                assert!(
                    store.bytes() <= 20_000,
                    "{policy}: over budget after insert {i}"
                );
                if i % 3 == 0 {
                    store.get(&format!("k{}", i / 2));
                }
            }
            check(&store);
        }
    }

    #[test]
    fn budget_holds_when_every_small_object_was_read() {
        let one = entry(1_000).size();
        let store = MemoryStore::new(10 * one, 1, 4 * one);
        for i in 0..10 {
            store.insert(key(&format!("k{i}")), entry(1_000));
            store.get(&format!("k{i}"));
        }
        // Growing an entry in place adds bytes without adding an unread
        // object, so the small queue has nothing it may evict.
        let out = store.insert(key("k9"), entry(3_000));
        assert!(out.stored);
        assert!(!out.evicted.is_empty());
        assert!(store.bytes() <= store.capacity());
    }

    #[test]
    fn scan_does_not_evict_a_hot_key() {
        for policy in PolicyKind::ALL {
            // Room for about ten objects.
            let store =
                MemoryStore::with_policy(10 * (entry(1_000).size()) + 10, 1, 1 << 16, policy);
            store.insert(key("hot"), entry(1_000));
            for i in 0..1_000 {
                store.get("hot");
                store.insert(key(&format!("scan{i}")), entry(1_000));
            }
            assert!(
                store.get("hot").is_some(),
                "{policy}: hot key was evicted by a scan"
            );
        }
    }

    #[test]
    fn evicted_entries_are_returned() {
        for policy in PolicyKind::ALL {
            let one = entry(1_000).size();
            let store = MemoryStore::with_policy(3 * one, 1, one, policy);
            let mut evicted = Vec::new();
            for i in 0..10 {
                let out = store.insert(key(&format!("k{i}")), entry(1_000));
                assert!(out.stored);
                evicted.extend(out.evicted);
            }
            assert_eq!(evicted.len() + store.len(), 10, "{policy}");
            if policy != PolicyKind::WTinyLfu {
                // W-TinyLFU's first victims are candidates losing duels.
                assert_eq!(&*evicted[0].0, "k0", "{policy}");
            }
            let mut names: Vec<_> = evicted.iter().map(|(k, _)| k.to_string()).collect();
            names.extend(store.keys().iter().map(|k| k.to_string()));
            names.sort();
            names.dedup();
            assert_eq!(names.len(), 10);
            check(&store);
        }
    }

    #[test]
    fn main_queue_gives_read_objects_another_round() {
        let one = entry(1_000).size();
        let store = MemoryStore::new(4 * one, 1, one);
        // Fill the main queue through ghost hits.
        for k in ["a", "b", "c"] {
            store.insert(key(k), entry(1_000));
        }
        for i in 0..8 {
            store.insert(key(&format!("f{i}")), entry(1_000));
        }
        for k in ["a", "b", "c"] {
            store.insert(key(k), entry(1_000));
        }
        store.get("a");
        store.get("a");
        for i in 0..20 {
            store.insert(key(&format!("g{i}")), entry(1_000));
        }
        assert!(store.peek("a").is_some());
    }

    #[test]
    fn tinylfu_hits_are_buffered_then_counted() {
        let one = entry(1_000).size();
        // One shard of 200 objects: a 2-object window, the rest main.
        let store = MemoryStore::with_policy(200 * one, 1, one, PolicyKind::WTinyLfu);
        for i in 0..200 {
            store.insert(key(&format!("k{i}")), entry(1_000));
        }
        let frequency = |k: &str| {
            let cell = &store.cells[0];
            let n = lock(&cell.reads).iter().filter(|q| &***q == k).count();
            (n, read(&cell.shard).policy.len())
        };
        for _ in 0..READ_BUFFER - 1 {
            assert!(store.get("k0").is_some());
        }
        // Not yet replayed: the policy has not seen the reads.
        assert_eq!(frequency("k0"), (READ_BUFFER - 1, 200));
        store.get("k0");
        assert_eq!(frequency("k0").0, 0, "a full buffer is replayed");
        store.get("k1");
        assert_eq!(frequency("k1").0, 1);
        // An insert replays what is queued before it decides anything.
        store.insert(key("new"), entry(1_000));
        assert_eq!(frequency("k1").0, 0);
        // k0 and k1 were read since they went in, so a scan of objects
        // seen once never displaces them.
        for i in 0..2_000 {
            store.insert(key(&format!("scan{i}")), entry(1_000));
        }
        assert!(store.peek("k0").is_some());
        assert!(store.peek("k1").is_some());
        check(&store);
    }

    #[test]
    fn switching_policy_keeps_every_object() {
        let one = entry(1_000).size();
        let store = MemoryStore::with_policy(100 * one, 4, one, PolicyKind::S3Fifo);
        for i in 0..300 {
            store.insert(key(&format!("k{i}")), tagged(1_000, "t"));
            store.get(&format!("k{}", i / 3));
        }
        let mut before = store.keys();
        before.sort();
        let bytes = store.bytes();
        let order = [
            PolicyKind::Sieve,
            PolicyKind::WTinyLfu,
            PolicyKind::S3Fifo,
            PolicyKind::WTinyLfu,
            PolicyKind::Sieve,
            PolicyKind::S3Fifo,
        ];
        for policy in order {
            store.get("k1");
            assert!(
                store.set_policy(policy).is_empty(),
                "{policy} dropped objects"
            );
            assert_eq!(store.policy(), policy);
            let mut after = store.keys();
            after.sort();
            assert_eq!(after, before);
            assert_eq!(store.bytes(), bytes);
            assert_eq!(store.capacity(), 100 * one / 4 * 4);
            check(&store);
            // The new policy evicts from here on.
            for i in 0..50 {
                store.insert(key(&format!("{policy}{i}")), tagged(1_000, "t"));
                assert!(store.bytes() <= store.capacity());
            }
            check(&store);
            before = store.keys();
            before.sort();
        }
        // Switching to the policy in use changes nothing.
        assert!(store.set_policy(PolicyKind::S3Fifo).is_empty());
        assert_eq!(store.purge_tag("t").len(), before.len());
        assert!(store.is_empty());
    }

    #[test]
    fn keys_lists_everything() {
        let store = MemoryStore::new(1 << 20, 8, 1 << 16);
        for i in 0..20 {
            store.insert(key(&format!("k{i}")), entry(10));
        }
        let mut keys: Vec<_> = store.keys().iter().map(|k| k.to_string()).collect();
        keys.sort();
        assert_eq!(keys.len(), 20);
    }

    #[test]
    fn concurrent_reads_writes_removals_and_switches() {
        for policy in PolicyKind::ALL {
            let store = Arc::new(MemoryStore::with_policy(200_000, 8, 10_000, policy));
            let threads: Vec<_> = (0..8)
                .map(|t| {
                    let store = store.clone();
                    std::thread::spawn(move || {
                        for i in 0..5_000 {
                            let k = format!("k{}", (i * 7 + t * 13) % 300);
                            match i % 4 {
                                0 => {
                                    store.insert(key(&k), entry(100 + (i % 900)));
                                }
                                1 => {
                                    store.remove(&k);
                                }
                                _ => {
                                    store.get(&k);
                                }
                            }
                            if t == 0 && i % 1_000 == 999 {
                                let next = PolicyKind::ALL[(i / 1_000) % 3];
                                store.set_policy(next);
                            }
                        }
                    })
                })
                .collect();
            for t in threads {
                t.join().unwrap();
            }
            assert!(store.bytes() <= store.capacity());
            let counted: usize = store
                .keys()
                .iter()
                .filter_map(|k| store.peek(k))
                .map(|e| e.size())
                .sum();
            assert_eq!(counted, store.bytes());
            check(&store);
        }
    }
}
