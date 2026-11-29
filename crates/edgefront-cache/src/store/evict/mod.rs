//! Eviction policies for the stores, kept apart from the stores' entries so
//! the simulator (`crate::sim`) runs the very code a store runs.
//!
//! Each policy holds keys and byte sizes only, and reports what it evicts
//! through a callback, so the caller drops or demotes the entries it keeps
//! elsewhere.
//!
//! - [`s3fifo`]: S3-FIFO (Yang et al., SOSP 2023), the memory tier's
//!   default: a small FIFO queue for new objects, a main FIFO queue for
//!   objects read again, and a ghost queue of recently evicted hashes. A
//!   hit bumps a two-bit counter and moves nothing.
//! - [`sieve`]: SIEVE (Zhang et al., NSDI 2024), a FIFO queue with one
//!   visited bit per object and a hand that sweeps from the oldest object
//!   to the newest. A hit sets a bit and moves nothing.
//! - [`tinylfu`]: W-TinyLFU (Einziger et al., ACM ToS 2017), a small LRU
//!   window in front of a segmented LRU whose entry is guarded by a
//!   count-min sketch of recent accesses: an object leaving the window
//!   gets in only if it is estimated more popular than the object it
//!   would displace.
//!
//! [`Eviction`] is what a store holds: one object-safe interface over all
//! three, chosen at run time by [`PolicyKind`], so a store can be built
//! with any of them from config and switched to another while it serves
//! ([`rebuild`]). Each policy can hold a value with each key, so a store
//! keeps its entries in the policy itself and a hit is one hash lookup.

pub mod s3fifo;
pub mod sieve;
pub mod tinylfu;

use std::borrow::Borrow;
use std::fmt;
use std::hash::Hash;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use s3fifo::S3Fifo;
use sieve::Sieve;
use tinylfu::TinyLfu;

/// What an insert did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Inserted {
    /// The key was new and is now held.
    Stored,
    /// The key was held: its size is updated in place. SIEVE and W-TinyLFU
    /// count the write as a read; S3-FIFO does not.
    Replaced,
    /// The object went in but lost its admission duel at once (W-TinyLFU
    /// only: it was larger than the window and less popular than the
    /// victim), and was handed back to the eviction callback with the
    /// others.
    Rejected,
    /// The object is larger than the whole capacity and was not stored. A
    /// replaced key whose new size is too large is removed.
    TooLarge,
}

/// The eviction policies a store can run, by the names config and the
/// simulator use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PolicyKind {
    #[default]
    S3Fifo,
    Sieve,
    WTinyLfu,
}

impl PolicyKind {
    pub const ALL: [PolicyKind; 3] = [PolicyKind::S3Fifo, PolicyKind::Sieve, PolicyKind::WTinyLfu];

    pub fn name(self) -> &'static str {
        match self {
            PolicyKind::S3Fifo => "s3fifo",
            PolicyKind::Sieve => "sieve",
            PolicyKind::WTinyLfu => "wtinylfu",
        }
    }

    /// An empty policy of this kind holding up to `capacity` bytes.
    pub fn build<K, V, Q>(self, capacity: u64) -> Box<dyn Eviction<K, V, Q>>
    where
        K: Hash + Eq + Clone + Send + Sync + Borrow<Q> + 'static,
        V: Send + Sync + 'static,
        Q: Hash + Eq + ?Sized + 'static,
    {
        match self {
            PolicyKind::S3Fifo => Box::new(S3Fifo::<K, V>::with_values(capacity)),
            PolicyKind::Sieve => Box::new(Sieve::<K, V>::with_values(capacity)),
            PolicyKind::WTinyLfu => Box::new(TinyLfu::<K, V>::with_values(capacity)),
        }
    }
}

impl fmt::Display for PolicyKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for PolicyKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        PolicyKind::ALL
            .into_iter()
            .find(|k| k.name() == s)
            .ok_or_else(|| {
                format!("unknown eviction policy {s:?}: expected s3fifo, sieve or wtinylfu")
            })
    }
}

/// What a read found.
#[derive(Debug, PartialEq, Eq)]
pub enum Read<'a, K, V> {
    Miss,
    /// Held, and the hit is counted.
    Counted(&'a V),
    /// Held, but the hit can only be counted through
    /// [`Eviction::read_exclusive`]: the caller passes the key on later.
    Deferred(&'a K, &'a V),
}

/// An eviction policy holding objects (a key, a value and a byte size), as
/// a store drives it. Lookups take a `&Q` the key borrows as, so a store
/// keyed by `Arc<str>` looks up a `&str`.
///
/// Reads come in two steps, because a store counts hits under a shared
/// lock: [`read`](Eviction::read) counts a hit through `&self` when the
/// policy can (S3-FIFO's counter and SIEVE's bit are atomics), and says
/// [`Read::Deferred`] when it cannot (W-TinyLFU moves the object and
/// counts it in its sketch). The store hands such hits to
/// [`read_exclusive`](Eviction::read_exclusive) later, under its exclusive
/// lock.
pub trait Eviction<K, V, Q: ?Sized = K>: Send + Sync
where
    K: Borrow<Q>,
{
    fn kind(&self) -> PolicyKind;

    /// Looks `key` up and counts the hit when it can through `&self`.
    fn read(&self, key: &Q) -> Read<'_, K, V>;

    /// Counts a hit on `key`, if it is held.
    fn read_exclusive(&mut self, key: &Q);

    /// The value held for `key`, without counting a read.
    fn peek(&self, key: &Q) -> Option<&V>;

    fn contains(&self, key: &Q) -> bool {
        self.peek(key).is_some()
    }

    /// Stores `value` under `key` at `size` bytes, evicting until within
    /// budget and handing each evicted object to `evicted`. A replaced
    /// value is dropped.
    fn insert(
        &mut self,
        key: K,
        value: V,
        size: u64,
        evicted: &mut dyn FnMut(K, V, u64),
    ) -> Inserted;

    /// Removes `key`, returning it with its value and size.
    fn remove(&mut self, key: &Q) -> Option<(K, V, u64)>;

    /// Changes the byte budget, evicting down to a smaller one.
    fn set_capacity(&mut self, capacity: u64, evicted: &mut dyn FnMut(K, V, u64));

    fn capacity(&self) -> u64;

    /// Bytes held.
    fn bytes(&self) -> u64;

    /// Objects held.
    fn len(&self) -> usize;

    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Every key and its size, least valuable first.
    fn order(&self) -> Vec<(K, u64)>;

    /// Every object, least valuable first, taken out: for handing the
    /// contents to another policy.
    fn into_order(self: Box<Self>) -> Vec<(K, V, u64)>;
}

/// The trait over each policy's inherent methods.
macro_rules! eviction {
    ($ty:ident, $kind:expr, |$p:ident, $key:ident| $read:expr) => {
        impl<K, V, Q> Eviction<K, V, Q> for $ty<K, V>
        where
            K: Hash + Eq + Clone + Send + Sync + Borrow<Q>,
            V: Send + Sync,
            Q: Hash + Eq + ?Sized,
        {
            fn kind(&self) -> PolicyKind {
                $kind
            }
            fn read(&self, key: &Q) -> Read<'_, K, V> {
                let ($p, $key) = (self, key);
                $read
            }
            fn read_exclusive(&mut self, key: &Q) {
                self.get(key);
            }
            fn peek(&self, key: &Q) -> Option<&V> {
                $ty::peek(self, key)
            }
            fn insert(
                &mut self,
                key: K,
                value: V,
                size: u64,
                evicted: &mut dyn FnMut(K, V, u64),
            ) -> Inserted {
                self.put(key, value, size, evicted)
            }
            fn remove(&mut self, key: &Q) -> Option<(K, V, u64)> {
                self.take(key)
            }
            fn set_capacity(&mut self, capacity: u64, evicted: &mut dyn FnMut(K, V, u64)) {
                self.set_capacity_with(capacity, evicted)
            }
            fn capacity(&self) -> u64 {
                $ty::capacity(self)
            }
            fn bytes(&self) -> u64 {
                $ty::bytes(self)
            }
            fn len(&self) -> usize {
                $ty::len(self)
            }
            fn order(&self) -> Vec<(K, u64)> {
                $ty::order(self)
            }
            fn into_order(self: Box<Self>) -> Vec<(K, V, u64)> {
                $ty::into_order(*self)
            }
        }
    };
}

eviction!(
    S3Fifo,
    PolicyKind::S3Fifo,
    |p, key| match p.get_value(key) {
        Some(v) => Read::Counted(v),
        None => Read::Miss,
    }
);
eviction!(Sieve, PolicyKind::Sieve, |p, key| match p.get_value(key) {
    Some(v) => Read::Counted(v),
    None => Read::Miss,
});
eviction!(
    TinyLfu,
    PolicyKind::WTinyLfu,
    |p, key| match p.peek_entry(key) {
        Some((k, v)) => Read::Deferred(k, v),
        None => Read::Miss,
    }
);

/// Replaces `policy` with one of kind `kind` holding what it held, at its
/// capacity: every object is inserted, least valuable first, so the most
/// valuable are the newest. Read counts do not carry over. Nothing is
/// evicted unless the new policy refuses an object (it cannot when the old
/// one was within budget), and anything that is goes to `evicted`.
pub fn rebuild<K, V, Q>(
    policy: &mut Box<dyn Eviction<K, V, Q>>,
    kind: PolicyKind,
    evicted: &mut dyn FnMut(K, V, u64),
) where
    K: Hash + Eq + Clone + Send + Sync + Borrow<Q> + 'static,
    V: Send + Sync + 'static,
    Q: Hash + Eq + ?Sized + 'static,
{
    let capacity = policy.capacity();
    let old = std::mem::replace(policy, kind.build(capacity));
    for (key, value, size) in old.into_order() {
        if size > capacity {
            evicted(key, value, size);
        } else {
            policy.insert(key, value, size, evicted);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use proptest::prelude::*;

    use super::*;

    type Policy = Box<dyn Eviction<u64, u64>>;

    fn read(p: &mut Policy, key: u64) -> Option<u64> {
        let (value, deferred) = match p.read(&key) {
            Read::Miss => return None,
            Read::Counted(&v) => (v, false),
            Read::Deferred(&k, &v) => {
                assert_eq!(k, key);
                (v, true)
            }
        };
        if deferred {
            p.read_exclusive(&key);
        }
        Some(value)
    }

    #[test]
    fn names_round_trip() {
        for kind in PolicyKind::ALL {
            assert_eq!(kind.name().parse::<PolicyKind>(), Ok(kind));
            assert_eq!(kind.to_string(), kind.name());
            let json = serde_json::to_string(&kind).unwrap();
            assert_eq!(json, format!("\"{}\"", kind.name()));
            assert_eq!(serde_json::from_str::<PolicyKind>(&json).unwrap(), kind);
            assert_eq!(kind.build::<u64, (), u64>(10).kind(), kind);
        }
        assert!("lru".parse::<PolicyKind>().is_err());
        assert_eq!(PolicyKind::default(), PolicyKind::S3Fifo);
    }

    #[test]
    fn only_tinylfu_defers_reads_and_values_travel() {
        for kind in PolicyKind::ALL {
            let mut p: Box<dyn Eviction<std::sync::Arc<str>, String, str>> = kind.build(100);
            p.insert("a".into(), "one".into(), 10, &mut |_, _, _| panic!("room"));
            match p.read("a") {
                Read::Counted(v) => {
                    assert_ne!(kind, PolicyKind::WTinyLfu);
                    assert_eq!(v, "one");
                }
                Read::Deferred(k, v) => {
                    assert_eq!(kind, PolicyKind::WTinyLfu);
                    assert_eq!((&**k, v.as_str()), ("a", "one"));
                }
                Read::Miss => panic!("{kind}: held"),
            }
            assert_eq!(p.read("b"), Read::Miss);
            p.read_exclusive("a");
            p.read_exclusive("b");
            assert!(p.contains("a") && !p.contains("b"));
            assert_eq!(p.peek("a").map(String::as_str), Some("one"));
            assert_eq!(
                p.insert("a".into(), "two".into(), 20, &mut |_, _, _| ()),
                Inserted::Replaced
            );
            assert_eq!(p.peek("a").map(String::as_str), Some("two"));
            assert_eq!((p.len(), p.bytes(), p.capacity()), (1, 20, 100));
            let mut out = Vec::new();
            assert_eq!(
                p.insert("a".into(), "big".into(), 101, &mut |k, v, s| out
                    .push((k, v, s))),
                Inserted::TooLarge
            );
            assert_eq!(out, [("a".into(), "two".to_string(), 20)]);
            p.insert("c".into(), "three".into(), 30, &mut |_, _, _| ());
            assert_eq!(p.remove("c"), Some(("c".into(), "three".into(), 30)));
            assert!(p.is_empty());
        }
    }

    /// Every policy, driven through the trait, keeps its budget and the
    /// same account of what it holds: what went in, with its value, less
    /// what it evicted or was removed.
    fn drive(kind: PolicyKind, capacity: u64, ops: &[(u8, u16, u64)]) -> Result<(), TestCaseError> {
        let mut p: Policy = kind.build(capacity);
        let mut held: HashMap<u64, (u64, u64)> = HashMap::new();
        for (n, &(op, key, size)) in ops.iter().enumerate() {
            let (key, value) = (u64::from(key), n as u64);
            let mut out = Vec::new();
            match op % 5 {
                0 | 1 => {
                    let budget = p.capacity();
                    let did = p.insert(key, value, size, &mut |k, v, s| out.push((k, v, s)));
                    if did == Inserted::TooLarge {
                        prop_assert!(size > budget);
                    } else {
                        held.insert(key, (value, size));
                    }
                }
                2 => {
                    prop_assert_eq!(read(&mut p, key), held.get(&key).map(|h| h.0));
                }
                3 => {
                    prop_assert_eq!(p.remove(&key), held.remove(&key).map(|(v, s)| (key, v, s)));
                }
                _ => {
                    let smaller = capacity * 3 / 4 + size;
                    p.set_capacity(smaller.min(capacity), &mut |k, v, s| out.push((k, v, s)));
                }
            }
            for (k, v, s) in out {
                prop_assert_eq!(held.remove(&k), Some((v, s)));
            }
            prop_assert!(p.bytes() <= p.capacity());
            prop_assert_eq!(p.len(), held.len());
            prop_assert_eq!(p.bytes(), held.values().map(|h| h.1).sum::<u64>());
        }
        let order = p.order();
        prop_assert_eq!(order.len(), held.len());
        let keys: HashSet<u64> = order.iter().map(|&(k, _)| k).collect();
        prop_assert_eq!(keys.len(), held.len());
        let taken = p.into_order();
        prop_assert_eq!(
            taken.iter().map(|&(k, _, s)| (k, s)).collect::<Vec<_>>(),
            order
        );
        for (k, v, s) in taken {
            prop_assert_eq!(held.get(&k).copied(), Some((v, s)));
        }
        Ok(())
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(128))]

        #[test]
        fn every_policy_accounts_for_every_object(
            capacity in 1u64..400,
            ops in proptest::collection::vec((0u8..5, 0u16..60, 1u64..80), 1..800),
        ) {
            for kind in PolicyKind::ALL {
                drive(kind, capacity, &ops)?;
            }
        }

        /// Rebuilding into any kind keeps every object and its value.
        #[test]
        fn rebuilding_keeps_every_object(
            capacity in 50u64..2_000,
            trace in proptest::collection::vec((0u16..200, 1u64..50), 1..600),
        ) {
            for from in PolicyKind::ALL {
                for to in PolicyKind::ALL {
                    let mut p: Policy = from.build(capacity);
                    for (n, &(k, size)) in trace.iter().enumerate() {
                        if read(&mut p, u64::from(k)).is_none() {
                            p.insert(u64::from(k), n as u64, size, &mut |_, _, _| ());
                        }
                    }
                    let (bytes, mut before) = (p.bytes(), p.order());
                    let values: HashMap<u64, u64> =
                        before.iter().map(|&(k, _)| (k, *p.peek(&k).unwrap())).collect();
                    let mut lost = Vec::new();
                    rebuild(&mut p, to, &mut |k, _, s| lost.push((k, s)));
                    prop_assert!(lost.is_empty(), "{} to {} lost {:?}", from, to, lost);
                    prop_assert_eq!(p.kind(), to);
                    prop_assert_eq!(p.capacity(), capacity);
                    prop_assert_eq!(p.bytes(), bytes);
                    let mut after = p.order();
                    before.sort_unstable();
                    after.sort_unstable();
                    prop_assert_eq!(&after, &before);
                    for (k, _) in after {
                        prop_assert_eq!(p.peek(&k), values.get(&k));
                    }
                }
            }
        }
    }

    #[test]
    fn rebuilding_to_the_same_kind_keeps_the_order() {
        for kind in [PolicyKind::S3Fifo, PolicyKind::Sieve] {
            let mut p: Policy = kind.build(1_000);
            for k in 0..50 {
                p.insert(k, k, 7, &mut |_, _, _| ());
            }
            let before = p.order();
            rebuild(&mut p, kind, &mut |_, _, _| panic!("nothing is evicted"));
            assert_eq!(p.order(), before, "{kind}");
        }
    }
}
