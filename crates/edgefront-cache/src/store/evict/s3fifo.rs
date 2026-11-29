//! S3-FIFO eviction (Yang et al., "FIFO queues are all you need for cache
//! eviction", SOSP 2023), over byte sizes: the memory tier's default
//! policy.
//!
//! A small FIFO queue takes new objects and [`SMALL_PERCENT`] of the
//! bytes, a main FIFO queue takes objects that were read again, and a
//! ghost queue remembers the hashes of objects recently evicted from the
//! small queue. One-hit objects leave through the small queue without
//! disturbing the main queue, which is what makes the policy resistant to
//! scans; an object whose hash is still in the ghost queue goes straight
//! to main. Reads only bump a two-bit counter (an atomic), so a hit takes
//! a shared reference and never reorders anything.
//!
//! When over budget, the small queue gives up the next victim if it holds
//! at least its share (or main is empty), and the main queue otherwise;
//! if the first queue yields nothing, the other does. Leaving the small
//! queue, an object that was read moves to main instead of being evicted.
//! In main, each recorded read buys one more trip round the queue.
//!
//! Replacing an object keeps its queue and its count, and does not count
//! as a read. Removal is lazy: queue items carry the generation of the
//! object they were pushed for, a removed or re-inserted object's old
//! items are skipped when they reach the front, and the queues are
//! compacted once dead items outnumber live objects. The ghost queue is
//! bounded by the number of objects in main, and at least [`MIN_GHOSTS`].

use std::borrow::Borrow;
use std::collections::hash_map::Entry;
use std::collections::hash_map::RandomState;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{BuildHasher, BuildHasherDefault, Hash, Hasher};
use std::sync::atomic::{AtomicU8, Ordering};

use super::Inserted;

/// The small queue's share of the bytes, in percent (the paper's 10%).
pub const SMALL_PERCENT: u64 = 10;
/// The read count's cap.
pub const MAX_FREQ: u8 = 3;
/// The ghost queue's floor.
pub const MIN_GHOSTS: usize = 64;

/// Which FIFO queue an object is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Queue {
    Small,
    Main,
}

struct Slot<V> {
    value: V,
    size: u64,
    /// The key's hash, for the ghost queue.
    hash: u64,
    freq: AtomicU8,
    queue: Queue,
    generation: u64,
}

/// An S3-FIFO cache holding up to `capacity` bytes of objects: each a key,
/// a value of the caller's (`()` when it keeps its values elsewhere) and a
/// size.
pub struct S3Fifo<K, V = (), S = RandomState> {
    capacity: u64,
    map: HashMap<K, Slot<V>, S>,
    small: VecDeque<(K, u64)>,
    main: VecDeque<(K, u64)>,
    ghost: VecDeque<u64>,
    ghost_set: HashSet<u64, BuildHasherDefault<Spread>>,
    small_bytes: u64,
    main_bytes: u64,
    main_count: usize,
    next_generation: u64,
}

impl<K: Hash + Eq + Clone> S3Fifo<K> {
    pub fn new(capacity: u64) -> Self {
        Self::with_hasher(capacity, RandomState::new())
    }
}

impl<K: Hash + Eq + Clone, V> S3Fifo<K, V> {
    /// An empty cache holding values of type `V`.
    pub fn with_values(capacity: u64) -> Self {
        Self::with_hasher(capacity, RandomState::new())
    }
}

impl<K: Hash + Eq + Clone, V: Default, S: BuildHasher> S3Fifo<K, V, S> {
    /// [`S3Fifo::put`] with the default value.
    pub fn insert(&mut self, key: K, size: u64, mut evicted: impl FnMut(K, u64)) -> Inserted {
        self.put(key, V::default(), size, |k, _, s| evicted(k, s))
    }
}

impl<K: Hash + Eq + Clone, V, S: BuildHasher> S3Fifo<K, V, S> {
    pub fn with_hasher(capacity: u64, hasher: S) -> Self {
        S3Fifo {
            capacity,
            map: HashMap::with_hasher(hasher),
            small: VecDeque::new(),
            main: VecDeque::new(),
            ghost: VecDeque::new(),
            ghost_set: HashSet::default(),
            small_bytes: 0,
            main_bytes: 0,
            main_count: 0,
            next_generation: 0,
        }
    }

    pub fn capacity(&self) -> u64 {
        self.capacity
    }

    /// Bytes held.
    pub fn bytes(&self) -> u64 {
        self.small_bytes + self.main_bytes
    }

    /// Objects held.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Looks `key` up and counts the read, up to [`MAX_FREQ`]. True when
    /// it is held. Takes a shared reference: a lost increment under
    /// contention only makes the count approximate.
    pub fn get<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.get_value(key).is_some()
    }

    /// [`S3Fifo::get`], returning the value held.
    pub fn get_value<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let slot = self.map.get(key)?;
        let freq = slot.freq.load(Ordering::Relaxed);
        if freq < MAX_FREQ {
            slot.freq.store(freq + 1, Ordering::Relaxed);
        }
        Some(&slot.value)
    }

    /// The value held for `key`, without counting a read.
    pub fn peek<Q>(&self, key: &Q) -> Option<&V>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.map.get(key).map(|s| &s.value)
    }

    /// Whether `key` is held, without counting a read.
    pub fn contains<Q>(&self, key: &Q) -> bool
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.map.contains_key(key)
    }

    /// The queue `key` is in.
    pub fn queue_of<Q>(&self, key: &Q) -> Option<Queue>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.map.get(key).map(|s| s.queue)
    }

    /// The size `key` is held at.
    pub fn size_of<Q>(&self, key: &Q) -> Option<u64>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.map.get(key).map(|s| s.size)
    }

    /// Hashes in the ghost queue.
    pub fn ghosts(&self) -> usize {
        self.ghost.len()
    }

    /// Objects in the main queue.
    pub fn main_len(&self) -> usize {
        self.main_count
    }

    /// Items in both queues, dead ones included.
    pub fn queued(&self) -> usize {
        self.small.len() + self.main.len()
    }

    /// Stores `value` under `key` at `size` bytes, evicting until the
    /// cache is within budget and handing each evicted object to
    /// `evicted`, in the order decided. A replaced value is dropped.
    pub fn put(
        &mut self,
        key: K,
        value: V,
        size: u64,
        mut evicted: impl FnMut(K, V, u64),
    ) -> Inserted {
        if size > self.capacity {
            if let Some((key, slot)) = self.map.remove_entry(&key) {
                self.account_removed(&slot);
                evicted(key, slot.value, slot.size);
            }
            return Inserted::TooLarge;
        }
        let hash = self.map.hasher().hash_one(&key);
        let did = match self.map.entry(key) {
            Entry::Occupied(mut held) => {
                let slot = held.get_mut();
                let old = std::mem::replace(&mut slot.size, size);
                slot.value = value;
                match slot.queue {
                    Queue::Small => self.small_bytes = self.small_bytes - old + size,
                    Queue::Main => self.main_bytes = self.main_bytes - old + size,
                }
                Inserted::Replaced
            }
            Entry::Vacant(new) => {
                let generation = self.next_generation;
                self.next_generation += 1;
                let key = new.key().clone();
                let queue = if self.ghost_set.contains(&hash) {
                    self.main.push_back((key, generation));
                    self.main_bytes += size;
                    self.main_count += 1;
                    Queue::Main
                } else {
                    self.small.push_back((key, generation));
                    self.small_bytes += size;
                    Queue::Small
                };
                new.insert(Slot {
                    value,
                    size,
                    hash,
                    freq: AtomicU8::new(0),
                    queue,
                    generation,
                });
                Inserted::Stored
            }
        };
        self.evict_to_capacity(&mut evicted);
        self.compact();
        did
    }

    /// Removes `key`, as a purge does, returning the size it was held at.
    /// A removed object does not enter the ghost queue.
    pub fn remove<Q>(&mut self, key: &Q) -> Option<u64>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        self.take(key).map(|(_, _, size)| size)
    }

    /// Removes `key`, returning it with its value and size.
    pub fn take<Q>(&mut self, key: &Q) -> Option<(K, V, u64)>
    where
        K: Borrow<Q>,
        Q: Hash + Eq + ?Sized,
    {
        let (key, slot) = self.map.remove_entry(key)?;
        self.account_removed(&slot);
        Some((key, slot.value, slot.size))
    }

    /// Changes the byte budget, evicting down to a smaller one.
    pub fn set_capacity(&mut self, capacity: u64, mut evicted: impl FnMut(K, u64)) {
        self.set_capacity_with(capacity, |k, _, s| evicted(k, s));
    }

    /// [`S3Fifo::set_capacity`], handing over each evicted value too.
    pub fn set_capacity_with(&mut self, capacity: u64, mut evicted: impl FnMut(K, V, u64)) {
        self.capacity = capacity;
        self.evict_to_capacity(&mut evicted);
        self.compact();
    }

    /// Every key and its size, in the order they would leave with no more
    /// reads: the small queue, then main, each oldest first.
    pub fn order(&self) -> Vec<(K, u64)> {
        let live = |queue: Queue| {
            move |(k, g): &(K, u64)| {
                let slot = self.map.get(k)?;
                (slot.generation == *g && slot.queue == queue).then(|| (k.clone(), slot.size))
            }
        };
        let mut out: Vec<(K, u64)> = self.small.iter().filter_map(live(Queue::Small)).collect();
        out.extend(self.main.iter().filter_map(live(Queue::Main)));
        out
    }

    /// [`S3Fifo::order`], taking every object out.
    pub fn into_order(mut self) -> Vec<(K, V, u64)> {
        let mut out = Vec::with_capacity(self.map.len());
        for queue in [Queue::Small, Queue::Main] {
            let items = match queue {
                Queue::Small => std::mem::take(&mut self.small),
                Queue::Main => std::mem::take(&mut self.main),
            };
            for (key, generation) in items {
                if self
                    .map
                    .get(&key)
                    .is_some_and(|s| s.generation == generation && s.queue == queue)
                {
                    let (key, slot) = self.map.remove_entry(&key).expect("just found");
                    out.push((key, slot.value, slot.size));
                }
            }
        }
        out
    }

    fn account_removed(&mut self, slot: &Slot<V>) {
        match slot.queue {
            Queue::Small => self.small_bytes -= slot.size,
            Queue::Main => {
                self.main_bytes -= slot.size;
                self.main_count -= 1;
            }
        }
    }

    fn evict_to_capacity(&mut self, evicted: &mut impl FnMut(K, V, u64)) {
        while self.bytes() > self.capacity {
            let small_share = self.capacity * SMALL_PERCENT / 100;
            // When every object in the small queue was read, they all move
            // to the main queue and the small queue yields nothing; the
            // main queue must then give up a victim instead.
            let out = if (self.small_bytes >= small_share && !self.small.is_empty())
                || self.main.is_empty()
            {
                self.evict_small().or_else(|| self.evict_main())
            } else {
                self.evict_main().or_else(|| self.evict_small())
            };
            match out {
                Some((key, value, size)) => evicted(key, value, size),
                None => break,
            }
        }
    }

    /// Objects read while in the small queue move to the main queue; the
    /// rest are evicted and remembered in the ghost queue. Items of
    /// removed and replaced objects are skipped.
    fn evict_small(&mut self) -> Option<(K, V, u64)> {
        while let Some((key, generation)) = self.small.pop_front() {
            let Some(slot) = self.map.get_mut(&key) else {
                continue;
            };
            if slot.generation != generation || slot.queue != Queue::Small {
                continue;
            }
            let size = slot.size;
            if *slot.freq.get_mut() > 0 {
                *slot.freq.get_mut() = 0;
                slot.queue = Queue::Main;
                self.small_bytes -= size;
                self.main_bytes += size;
                self.main_count += 1;
                self.main.push_back((key, generation));
                continue;
            }
            let hash = slot.hash;
            let slot = self.map.remove(&key).expect("just found");
            self.small_bytes -= size;
            self.remember(hash);
            return Some((key, slot.value, size));
        }
        None
    }

    /// Objects in the main queue get one more round per recorded read.
    fn evict_main(&mut self) -> Option<(K, V, u64)> {
        while let Some((key, generation)) = self.main.pop_front() {
            let Some(slot) = self.map.get_mut(&key) else {
                continue;
            };
            if slot.generation != generation || slot.queue != Queue::Main {
                continue;
            }
            let freq = slot.freq.get_mut();
            if *freq > 0 {
                *freq -= 1;
                self.main.push_back((key, generation));
                continue;
            }
            let size = slot.size;
            let slot = self.map.remove(&key).expect("just found");
            self.main_bytes -= size;
            self.main_count -= 1;
            return Some((key, slot.value, size));
        }
        None
    }

    fn remember(&mut self, hash: u64) {
        if self.ghost_set.insert(hash) {
            self.ghost.push_back(hash);
        }
        let limit = self.main_count.max(MIN_GHOSTS);
        while self.ghost.len() > limit {
            if let Some(old) = self.ghost.pop_front() {
                self.ghost_set.remove(&old);
            }
        }
    }

    /// Drops queue items left behind by removals once they outnumber live
    /// keys.
    fn compact(&mut self) {
        if self.small.len() + self.main.len() <= 2 * self.map.len() + 64 {
            return;
        }
        let map = &self.map;
        let live = |queue: Queue| {
            move |(k, g): &(K, u64)| {
                map.get(k)
                    .is_some_and(|s| s.generation == *g && s.queue == queue)
            }
        };
        self.small.retain(live(Queue::Small));
        self.main.retain(live(Queue::Main));
    }
}

/// The ghost set's hasher: its values are already the keys' hashes from
/// the map's keyed hasher, so they are used as they are.
#[derive(Default)]
struct Spread(u64);

impl Hasher for Spread {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.0 = (self.0 << 8) | u64::from(b);
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(order: &[(u64, u64)]) -> Vec<u64> {
        order.iter().map(|&(k, _)| k).collect()
    }

    #[test]
    fn one_hit_objects_leave_through_the_small_queue() {
        let mut c = S3Fifo::new(4);
        for k in 0..4 {
            assert_eq!(c.insert(k, 1, |_, _| ()), Inserted::Stored);
        }
        assert!(c.get(&0));
        let mut out = Vec::new();
        c.insert(4, 1, |k, s| out.push((k, s)));
        // 0 was read, so it moves to main; 1 is the oldest unread.
        assert_eq!(out, [(1, 1)]);
        assert_eq!(c.queue_of(&0), Some(Queue::Main));
        assert_eq!(keys(&c.order()), [2, 3, 4, 0]);
        assert_eq!(c.ghosts(), 1);
    }

    #[test]
    fn a_ghost_goes_straight_to_main() {
        let mut c = S3Fifo::new(2);
        c.insert(1, 1, |_, _| ());
        c.insert(2, 1, |_, _| ());
        c.insert(3, 1, |_, _| ());
        assert!(!c.contains(&1));
        let mut out = Vec::new();
        c.insert(1, 1, |k, _| out.push(k));
        assert_eq!(c.queue_of(&1), Some(Queue::Main));
        assert_eq!(out, [2]);
    }

    #[test]
    fn main_gives_one_more_round_per_read() {
        // A 100-byte budget leaves the small queue a 10-byte share.
        let mut c = S3Fifo::new(100);
        for k in 0..10 {
            c.insert(k, 9, |_, _| ());
            c.get(&k);
        }
        c.insert(100, 9, |_, _| ());
        let mut out = Vec::new();
        c.insert(101, 2, |k, _| out.push(k));
        // Leaving the small queue, every read object moved to main.
        assert_eq!(out, [100]);
        assert_eq!(c.main_len(), 10);
        c.get(&1);
        c.get(&1);
        // With the small queue under its share, main gives up each victim.
        out.clear();
        for _ in 0..5 {
            c.set_capacity(c.capacity() - 9, |k, _| out.push(k));
        }
        assert_eq!(out, [0, 2, 3, 4, 5]);
        assert!(c.contains(&1), "two reads bought 1 more rounds");
        assert_eq!(c.queue_of(&101), Some(Queue::Small));
    }

    #[test]
    fn the_ghost_queue_is_bounded() {
        let mut c = S3Fifo::new(2);
        for k in 0..5_000u64 {
            c.insert(k, 1, |_, _| ());
        }
        assert_eq!(c.main_len(), 0);
        assert_eq!(c.ghosts(), MIN_GHOSTS);
        assert_eq!(c.ghost.len(), c.ghost_set.len());
    }

    #[test]
    fn replace_keeps_the_queue_and_counts_no_read() {
        let mut c = S3Fifo::new(10);
        c.insert(1, 2, |_, _| ());
        assert_eq!(c.insert(1, 5, |_, _| ()), Inserted::Replaced);
        assert_eq!(c.bytes(), 5);
        assert_eq!(c.size_of(&1), Some(5));
        assert_eq!(c.queue_of(&1), Some(Queue::Small));
        let mut out = Vec::new();
        assert_eq!(c.insert(1, 11, |k, s| out.push((k, s))), Inserted::TooLarge);
        assert_eq!(out, [(1, 5)]);
        assert!(c.is_empty());
        assert_eq!(c.bytes(), 0);
        assert_eq!(c.insert(2, 11, |_, _| ()), Inserted::TooLarge);
    }

    #[test]
    fn removal_and_shrinking() {
        let mut c = S3Fifo::new(10);
        for k in 0..10 {
            c.insert(k, 1, |_, _| ());
        }
        assert_eq!(c.remove(&3), Some(1));
        assert_eq!(c.remove(&3), None);
        assert_eq!(c.len(), 9);
        let mut out = Vec::new();
        c.set_capacity(4, |k, _| out.push(k));
        assert_eq!(out, [0, 1, 2, 4, 5]);
        assert_eq!(c.capacity(), 4);
        assert_eq!(keys(&c.order()), [6, 7, 8, 9]);
    }

    #[test]
    fn dead_items_are_compacted() {
        let mut c = S3Fifo::new(1 << 20);
        for i in 0..10_000u64 {
            c.insert(i % 10, 1, |_, _| ());
            c.remove(&(i % 10));
        }
        assert!(c.queued() <= 2 * c.len() + 65);
    }

    #[test]
    fn readers_share_it_across_threads() {
        let mut c = S3Fifo::new(1_000);
        for k in 0..100u64 {
            c.insert(k, 1, |_, _| ());
        }
        std::thread::scope(|s| {
            for t in 0..4u64 {
                let c = &c;
                s.spawn(move || {
                    for i in 0..10_000u64 {
                        assert!(c.get(&((i * 7 + t) % 100)));
                    }
                });
            }
        });
        // Every object was read, so the first eviction pass promotes all.
        c.set_capacity(99, |_, _| ());
        assert_eq!(c.main_len(), 99);
    }
}
