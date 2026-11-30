//! The disk tier's admission filter: an object is written to disk on its
//! second request within a window, not its first.
//!
//! Most objects in a CDN trace are requested once. Writing every miss to
//! disk spends write endurance and disk bandwidth on objects that will never
//! be read from it; the memory tier holds a new object either way. With
//! admission on, the first sighting of a key only records it in a
//! [`Doorkeeper`], and the object stays in memory alone, *held back*. A
//! second sighting while the key is still remembered admits it: a later miss
//! stores it to both tiers, and a memory hit on a held-back object queues
//! its disk write then ([`crate::store::Cache::lookup`]).
//!
//! The doorkeeper is two Bloom filters, each remembering up to `window`
//! first sightings: the current one, which takes new keys, and the previous
//! one. When the current filter has taken `window` keys the previous one is
//! cleared and becomes current, so a key is remembered for between one and
//! two windows of later first sightings, and the filter's false-positive
//! rate never grows past what its size gives at `window` keys.
//!
//! Each filter is blocked: a key's hash picks one 64-byte block and sets
//! [`PROBES`] bits inside it, so a lookup or an insert touches one cache line
//! per filter. At [`BITS_PER_KEY`] bits per key that admits about 1% of keys
//! never seen before (a test holds it under 2%). The bits are atomics,
//! written with `fetch_or`, so every thread uses the filter without a lock;
//! two threads seeing a new key at once may both call it a first sighting,
//! which only delays that key's admission.
//!
//! Slices of a large object being streamed from the origin bypass the filter
//! ([`crate::store::Cache::store_streamed`]): the fill has already paid for
//! the transfer, memory cannot hold many slices for long, and a held-back
//! slice evicted from memory would cost a second fetch of its whole range.

use std::collections::hash_map::RandomState;
use std::fmt;
use std::hash::{BuildHasher, Hash};
use std::str::FromStr;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use serde::{Deserialize, Serialize};

/// Bits each filter spends per key of its window.
pub const BITS_PER_KEY: u64 = 10;

/// Bits set per key, all in one 512-bit block.
pub const PROBES: u32 = 7;

/// The default window: first sightings each filter remembers.
pub const DEFAULT_WINDOW: u64 = 1_000_000;

/// The largest window config accepts: two filters of 125 MB.
pub const MAX_WINDOW: u64 = 100_000_000;

/// Words in a block: 8 x 64 bits, one cache line.
const BLOCK_WORDS: usize = 8;

/// Which misses the disk tier writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AdmissionKind {
    /// Every stored object, as a write-through tier does.
    #[default]
    All,
    /// An object on its second request within the window.
    SecondHit,
}

impl AdmissionKind {
    pub const ALL: [AdmissionKind; 2] = [AdmissionKind::All, AdmissionKind::SecondHit];

    pub fn name(self) -> &'static str {
        match self {
            AdmissionKind::All => "all",
            AdmissionKind::SecondHit => "second-hit",
        }
    }
}

impl fmt::Display for AdmissionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for AdmissionKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        AdmissionKind::ALL
            .into_iter()
            .find(|k| k.name().eq_ignore_ascii_case(s))
            .ok_or_else(|| format!("unknown admission `{s}` (known: all, second-hit)"))
    }
}

/// Remembers first sightings for a window, in two rotating Bloom filters.
pub struct Doorkeeper<S = RandomState> {
    filters: [Box<[AtomicU64]>; 2],
    /// Index of the filter taking new keys.
    current: AtomicUsize,
    /// First sightings the current filter has taken.
    taken: AtomicU64,
    window: u64,
    /// Blocks per filter, minus one: a power of two.
    block_mask: u64,
    hasher: S,
}

impl Doorkeeper {
    /// A doorkeeper remembering `window` first sightings per filter, hashing
    /// keys with a random seed, so keys chosen to collide cannot be planned.
    pub fn new(window: u64) -> Self {
        Self::with_hasher(window, RandomState::new())
    }
}

impl<S: BuildHasher> Doorkeeper<S> {
    pub fn with_hasher(window: u64, hasher: S) -> Self {
        let window = window.max(1);
        let bits = window.saturating_mul(BITS_PER_KEY);
        let blocks = bits.div_ceil(BLOCK_WORDS as u64 * 64).next_power_of_two();
        let words = blocks as usize * BLOCK_WORDS;
        let filter = || (0..words).map(|_| AtomicU64::new(0)).collect();
        Doorkeeper {
            filters: [filter(), filter()],
            current: AtomicUsize::new(0),
            taken: AtomicU64::new(0),
            window,
            block_mask: blocks - 1,
            hasher,
        }
    }

    /// The hash [`admit_hash`](Self::admit_hash) takes for `key`.
    pub fn hash<Q: Hash + ?Sized>(&self, key: &Q) -> u64 {
        self.hasher.hash_one(key)
    }

    /// Whether `key` was seen within the window. If it was not, it is
    /// remembered now and the answer is false.
    pub fn admit<Q: Hash + ?Sized>(&self, key: &Q) -> bool {
        self.admit_hash(self.hash(key))
    }

    /// [`admit`](Self::admit) for a key already hashed: the simulator's ids
    /// come mixed.
    pub fn admit_hash(&self, hash: u64) -> bool {
        let (block, mask) = self.locate(hash);
        let cur = self.current.load(Ordering::Acquire);
        if self.holds(cur, block, &mask) || self.holds(cur ^ 1, block, &mask) {
            return true;
        }
        let filter = &self.filters[cur];
        for (i, m) in mask.iter().enumerate() {
            if *m != 0 {
                filter[block + i].fetch_or(*m, Ordering::Relaxed);
            }
        }
        if self.taken.fetch_add(1, Ordering::AcqRel) + 1 == self.window {
            self.rotate(cur);
        }
        false
    }

    /// Whether `key` is remembered, without remembering it.
    pub fn contains<Q: Hash + ?Sized>(&self, key: &Q) -> bool {
        let (block, mask) = self.locate(self.hash(key));
        let cur = self.current.load(Ordering::Acquire);
        self.holds(cur, block, &mask) || self.holds(cur ^ 1, block, &mask)
    }

    /// First sightings each filter remembers.
    pub fn window(&self) -> u64 {
        self.window
    }

    /// Bytes both filters take.
    pub fn bytes(&self) -> usize {
        2 * self.filters[0].len() * std::mem::size_of::<AtomicU64>()
    }

    /// The filters' first word and the bits to set in each of a block's
    /// words. The low bits of the hash pick the block; seven 9-bit fields
    /// above them each pick a bit of the block's 512.
    fn locate(&self, hash: u64) -> (usize, [u64; BLOCK_WORDS]) {
        let block = (hash & self.block_mask) as usize * BLOCK_WORDS;
        // The block uses the low bits, so the probes take the high 63 bits,
        // remixed so a small filter's probes do not repeat its block bits.
        let mut bits = hash.rotate_right(32).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let mut mask = [0u64; BLOCK_WORDS];
        for _ in 0..PROBES {
            let bit = (bits & 511) as usize;
            mask[bit / 64] |= 1 << (bit % 64);
            bits >>= 9;
        }
        (block, mask)
    }

    fn holds(&self, filter: usize, block: usize, mask: &[u64; BLOCK_WORDS]) -> bool {
        let words = &self.filters[filter][block..block + BLOCK_WORDS];
        words
            .iter()
            .zip(mask)
            .all(|(w, m)| w.load(Ordering::Relaxed) & m == *m)
    }

    /// Drops the previous filter's keys and makes it current. Only the
    /// insert that filled the window calls this, once per window.
    fn rotate(&self, full: usize) {
        let next = full ^ 1;
        for word in self.filters[next].iter() {
            word.store(0, Ordering::Relaxed);
        }
        self.current.store(next, Ordering::Release);
        self.taken.store(0, Ordering::Release);
    }
}

/// The mark on a memory entry the filter keeps off disk: the purge epoch
/// its fetch started at, plus one, so that the disk write queued on its
/// second sighting is checked against every purge since that fetch, as
/// the write would have been at once. Zero when the entry is not held back.
/// A copy of an entry starts unmarked.
#[derive(Default)]
pub struct HeldBack(AtomicU64);

impl HeldBack {
    /// Marks the entry held back, fetched at `epoch`.
    pub fn hold(&self, epoch: u64) {
        self.0.store(epoch.saturating_add(1), Ordering::Relaxed);
    }

    /// Whether the entry is held back.
    pub fn is_held(&self) -> bool {
        self.0.load(Ordering::Relaxed) != 0
    }

    /// The fetch epoch the entry was held back at, if it was.
    pub fn epoch(&self) -> Option<u64> {
        self.0.load(Ordering::Relaxed).checked_sub(1)
    }

    /// Clears the mark, returning the epoch for the one caller that
    /// cleared it: only that caller queues the disk write.
    pub fn release(&self) -> Option<u64> {
        self.0.swap(0, Ordering::Relaxed).checked_sub(1)
    }
}

impl Clone for HeldBack {
    fn clone(&self) -> Self {
        HeldBack::default()
    }
}

impl fmt::Debug for HeldBack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.epoch() {
            Some(e) => write!(f, "HeldBack({e})"),
            None => f.write_str("NotHeld"),
        }
    }
}

impl<S> fmt::Debug for Doorkeeper<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Doorkeeper")
            .field("window", &self.window)
            .field("blocks", &(self.block_mask + 1))
            .field("taken", &self.taken.load(Ordering::Relaxed))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Arc;

    use proptest::prelude::*;

    use super::*;

    #[test]
    fn second_sighting_is_admitted() {
        let d = Doorkeeper::new(1_000);
        assert!(!d.contains("h/a"));
        assert!(!d.admit("h/a"));
        assert!(d.contains("h/a"));
        assert!(d.admit("h/a"));
        assert!(d.admit("h/a"));
        assert!(!d.admit("h/b"));
        assert_eq!(d.window(), 1_000);
    }

    #[test]
    fn sizing_follows_the_window() {
        // 10 bits a key over 512-bit blocks, rounded up to a power of two.
        let d = Doorkeeper::new(1_000);
        assert_eq!(d.bytes(), 2 * 32 * 64);
        let d = Doorkeeper::new(DEFAULT_WINDOW);
        assert_eq!(d.bytes(), 2 * 32_768 * 64);
        assert_eq!(Doorkeeper::new(0).window(), 1);
        assert_eq!(Doorkeeper::new(1).bytes(), 2 * 64);
    }

    #[test]
    fn a_key_is_remembered_for_one_to_two_windows() {
        let d = Doorkeeper::new(1_000);
        assert!(!d.admit(&"old"));
        // Feeds first sightings of new keys until `n` were taken: a false
        // positive is admitted and takes no place in the window.
        let mut next = 0u64;
        let mut feed = |n: u64| {
            let mut taken = 0;
            while taken < n {
                taken += u64::from(!d.admit(&next));
                next += 1;
            }
        };
        // 999 more fill the first filter; it becomes previous, still held.
        feed(999);
        assert_eq!(d.current.load(Ordering::Relaxed), 1);
        assert!(d.contains(&"old"));
        feed(999);
        assert!(d.contains(&"old"));
        // The second window's last key drops the first.
        feed(1);
        assert_eq!(d.current.load(Ordering::Relaxed), 0);
        assert!(!d.contains(&"old"));
        assert!(!d.admit(&"old"));
        assert!(d.admit(&"old"));
    }

    #[test]
    fn false_positives_stay_near_one_percent() {
        let window = 100_000u64;
        let d = Doorkeeper::new(window);
        // Fill both filters to the brim: the worst case, just before a
        // rotation, has 2 x window keys remembered.
        for i in 0..2 * window - 1 {
            d.admit(&i);
        }
        let probes = 200_000u64;
        let false_hits = (10_000_000..10_000_000 + probes)
            .filter(|i| d.contains(i))
            .count() as f64;
        // Each filter alone: about 1%; either of two: under 2%.
        let rate = false_hits / probes as f64;
        assert!(rate < 0.02, "false positive rate {rate}");
    }

    #[test]
    fn every_bit_lands_in_one_block() {
        let d = Doorkeeper::new(10_000);
        for h in [0u64, 1, u64::MAX, 0xdead_beef, 1 << 63] {
            let (block, mask) = d.locate(h);
            assert_eq!(block % BLOCK_WORDS, 0);
            assert!(block + BLOCK_WORDS <= d.filters[0].len());
            let set: u32 = mask.iter().map(|m| m.count_ones()).sum();
            assert!((1..=PROBES).contains(&set), "{set} bits for {h:#x}");
        }
    }

    #[test]
    fn threads_share_one_filter() {
        let d = Arc::new(Doorkeeper::new(50_000));
        let threads: Vec<_> = (0..4u64)
            .map(|t| {
                let d = d.clone();
                std::thread::spawn(move || {
                    for i in 0..10_000u64 {
                        d.admit(&(t * 1_000_000 + i));
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        for t in 0..4u64 {
            for i in 0..10_000u64 {
                assert!(d.contains(&(t * 1_000_000 + i)));
            }
        }
    }

    #[test]
    fn kinds_by_name() {
        for k in AdmissionKind::ALL {
            assert_eq!(k.name().parse::<AdmissionKind>(), Ok(k));
            assert_eq!(k.to_string(), k.name());
        }
        assert_eq!("Second-Hit".parse(), Ok(AdmissionKind::SecondHit));
        assert!(
            "twice"
                .parse::<AdmissionKind>()
                .unwrap_err()
                .contains("second-hit")
        );
        assert_eq!(AdmissionKind::default(), AdmissionKind::All);
        assert!(format!("{:?}", Doorkeeper::new(10)).contains("window: 10"));
    }

    #[test]
    fn held_back_marks_are_released_once() {
        let h = HeldBack::default();
        assert!(!h.is_held());
        assert_eq!(format!("{h:?}"), "NotHeld");
        assert_eq!(h.release(), None);
        h.hold(0);
        assert!(h.is_held());
        assert_eq!(h.epoch(), Some(0));
        assert_eq!(format!("{h:?}"), "HeldBack(0)");
        assert!(!h.clone().is_held());
        assert_eq!(h.release(), Some(0));
        assert_eq!(h.release(), None);
        h.hold(41);
        assert_eq!(h.release(), Some(41));
    }

    proptest! {
        /// Against an exact model of the window: whatever was first seen
        /// in the current or previous window is always admitted (a Bloom
        /// filter has no false negatives), and the rotations happen when
        /// the model's do.
        #[test]
        fn never_forgets_within_the_window(
            window in 1u64..64,
            keys in prop::collection::vec(0u32..200, 1..600),
        ) {
            let d = Doorkeeper::new(window);
            let mut current: HashSet<u32> = HashSet::new();
            let mut previous: HashSet<u32> = HashSet::new();
            for k in keys {
                let remembered = current.contains(&k) || previous.contains(&k);
                let admitted = d.admit(&k);
                if remembered {
                    prop_assert!(admitted, "{k} forgotten");
                }
                if !admitted {
                    current.insert(k);
                    if current.len() as u64 == window {
                        previous = std::mem::take(&mut current);
                    }
                }
                prop_assert_eq!(d.taken.load(Ordering::Relaxed), current.len() as u64);
            }
        }
    }
}
