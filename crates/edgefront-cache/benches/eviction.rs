//! The per-operation cost of each eviction policy, through the
//! [`Eviction`] trait the memory tier holds and through the memory tier
//! itself.
//!
//! A full cache of 100,000 objects (one shard's worth on a default 16-shard
//! node: 256 MiB of 16 KiB objects is 16,384 a shard, so this is a busy
//! one) is driven three ways:
//!
//! - `hit`: a read of a held key, Zipf-skewed (s = 0.9), as a store counts
//!   it: through `read` where the policy can count under a shared lock,
//!   and `read_exclusive` where it cannot;
//! - `miss_insert`: an insert of a key not held into the full cache,
//!   which evicts one object (or, for W-TinyLFU, is often refused);
//! - `trace`: a lookup and, on a miss, an insert, over a skewed trace of
//!   twice as many distinct keys as fit, the simulator's pattern.
//!
//! Then `memory/get_hit` and `memory/insert_evict` time the same through
//! `MemoryStore`, with its 16 shards, its read-write locks, its tag index
//! and, for W-TinyLFU, its read buffer.
//!
//! `admission/*` times the disk tier's admission filter on the same keys:
//! `first` a key never seen (hashed, checked in both filters, recorded,
//! with the filters rotating every 100,000), `seen` a key remembered.

use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use edgefront_cache::object::{CachedObject, Entry, Key};
use edgefront_cache::policy::Freshness;
use edgefront_cache::store::admission::Doorkeeper;
use edgefront_cache::store::evict::{Eviction, PolicyKind, Read};
use edgefront_cache::store::memory::MemoryStore;
use http::{HeaderMap, StatusCode};

const OBJECTS: usize = 100_000;
/// Every object is this many bytes to the policies.
const SIZE: u64 = 1_000;
/// Operations per measured batch, cycling through a precomputed sequence.
const OPS: usize = 1 << 16;

/// SplitMix64, for repeatable sequences without a dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// `n` draws from a Zipf distribution over `0..objects` with s = 0.9, by
/// inverting the CDF over a table.
fn zipf(objects: usize, n: usize, seed: u64) -> Vec<usize> {
    let mut cdf = Vec::with_capacity(objects);
    let mut sum = 0.0;
    for rank in 1..=objects {
        sum += 1.0 / (rank as f64).powf(0.9);
        cdf.push(sum);
    }
    let mut rng = Rng(seed);
    (0..n)
        .map(|_| {
            let x = rng.unit() * sum;
            cdf.partition_point(|&c| c < x).min(objects - 1)
        })
        .collect()
}

fn keys(n: usize, prefix: &str) -> Vec<Key> {
    (0..n)
        .map(|i| Key::from(format!("https://example.com/{prefix}/{i}").as_str()))
        .collect()
}

type Policy = Box<dyn Eviction<Key, (), str>>;

/// A read as the memory tier makes it: counted at once where the policy
/// can, and replayed where it cannot (here at once, not batched).
fn read(p: &mut Policy, key: &str) -> bool {
    match p.read(key) {
        Read::Miss => false,
        Read::Counted(_) => true,
        Read::Deferred(..) => {
            p.read_exclusive(key);
            true
        }
    }
}

fn full(kind: PolicyKind, keys: &[Key]) -> Policy {
    let mut p: Policy = kind.build(OBJECTS as u64 * SIZE);
    for k in keys {
        p.insert(k.clone(), (), SIZE, &mut |_, _, _| ());
        // Read each once, so each policy holds a settled working set.
        read(&mut p, k);
    }
    p
}

fn policies(c: &mut Criterion) {
    let held = keys(OBJECTS, "held");
    let hits: Vec<Key> = zipf(OBJECTS, OPS, 1)
        .into_iter()
        .map(|i| held[i].clone())
        .collect();
    let fresh = keys(4 * OBJECTS, "fresh");
    let trace_keys = keys(2 * OBJECTS, "trace");
    let trace: Vec<Key> = zipf(2 * OBJECTS, OPS, 2)
        .into_iter()
        .map(|i| trace_keys[i].clone())
        .collect();

    let mut g = c.benchmark_group("evict");
    g.throughput(Throughput::Elements(OPS as u64));
    for kind in PolicyKind::ALL {
        let mut p = full(kind, &held);
        g.bench_function(BenchmarkId::new("hit", kind), |b| {
            b.iter(|| {
                for k in &hits {
                    black_box(read(&mut p, black_box(k)));
                }
            })
        });

        let mut p = full(kind, &held);
        let mut next = 0;
        g.bench_function(BenchmarkId::new("miss_insert", kind), |b| {
            b.iter(|| {
                for _ in 0..OPS {
                    // Four times as many fresh keys as fit, so a key comes
                    // round again long after it was evicted or refused.
                    let k = &fresh[next % fresh.len()];
                    next += 1;
                    black_box(p.insert(k.clone(), (), SIZE, &mut |_, _, _| ()));
                }
            })
        });

        let mut p: Policy = kind.build(OBJECTS as u64 * SIZE);
        for k in &trace {
            p.insert(k.clone(), (), SIZE, &mut |_, _, _| ());
        }
        g.bench_function(BenchmarkId::new("trace", kind), |b| {
            b.iter(|| {
                for k in &trace {
                    if !read(&mut p, k) {
                        p.insert(k.clone(), (), SIZE, &mut |_, _, _| ());
                    }
                }
            })
        });
    }
    g.finish();
}

fn entry() -> Arc<Entry> {
    let f = Freshness {
        lifetime: Duration::from_secs(60),
        corrected_initial_age: Duration::ZERO,
        response_time: SystemTime::UNIX_EPOCH,
    };
    let obj = CachedObject::new(
        StatusCode::OK,
        HeaderMap::new(),
        Bytes::from_static(&[b'x'; 512]),
        f,
        &HeaderMap::new(),
    );
    Arc::new(Entry::single(Arc::new(obj)))
}

fn memory(c: &mut Criterion) {
    let e = entry();
    let size = e.size();
    let held = keys(OBJECTS, "held");
    let hits: Vec<Key> = zipf(OBJECTS, OPS, 3)
        .into_iter()
        .map(|i| held[i].clone())
        .collect();
    let fresh = keys(4 * OBJECTS, "fresh");

    let mut g = c.benchmark_group("memory");
    g.throughput(Throughput::Elements(OPS as u64));
    for kind in PolicyKind::ALL {
        let store = MemoryStore::with_policy(OBJECTS * size + 16 * size, 16, size, kind);
        for k in &held {
            store.insert(k.clone(), e.clone());
        }
        g.bench_function(BenchmarkId::new("get_hit", kind), |b| {
            b.iter(|| {
                for k in &hits {
                    black_box(store.get(k));
                }
            })
        });
        let mut next = 0;
        g.bench_function(BenchmarkId::new("insert_evict", kind), |b| {
            b.iter(|| {
                for _ in 0..OPS {
                    let k = &fresh[next % fresh.len()];
                    next += 1;
                    black_box(store.insert(k.clone(), e.clone()));
                }
            })
        });
    }
    g.finish();
}

fn admission(c: &mut Criterion) {
    let held = keys(OBJECTS, "held");
    let fresh = keys(4 * OBJECTS, "fresh");
    let mut g = c.benchmark_group("admission");
    g.throughput(Throughput::Elements(OPS as u64));
    let filter = Doorkeeper::new(OBJECTS as u64);
    let mut next = 0;
    g.bench_function("first", |b| {
        b.iter(|| {
            for _ in 0..OPS {
                let k = &fresh[next % fresh.len()];
                next += 1;
                black_box(filter.admit(&**k));
            }
        })
    });
    let filter = Doorkeeper::new(2 * OBJECTS as u64);
    for k in &held {
        filter.admit(&**k);
    }
    let seen: Vec<Key> = zipf(OBJECTS, OPS, 5)
        .into_iter()
        .map(|i| held[i].clone())
        .collect();
    g.bench_function("seen", |b| {
        b.iter(|| {
            for k in &seen {
                black_box(filter.admit(&**k));
            }
        })
    });
    g.finish();
}

criterion_group!(benches, policies, memory, admission);
criterion_main!(benches);
