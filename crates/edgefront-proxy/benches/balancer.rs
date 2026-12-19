//! One pick of each balancing policy over 10 and 100 endpoints: a first
//! attempt (every endpoint a candidate, nothing tried) and a retry (one
//! endpoint already tried). For Maglev also a full table build at the
//! default 65,537 slots, and the key hash. Then a whole cluster's pick,
//! [`Balancer::pick`], over 1 to 1,000 round-robin endpoints in two
//! priority levels: reading each endpoint's availability, the priority
//! decision and the policy's pick, as every request and every mirrored
//! copy pays for it.

use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, Instant};

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use edgefront_core::chunked::Chunked;
use edgefront_core::clock::MonotonicClock;
use edgefront_core::config::Policy as PolicyName;
use edgefront_proxy::balancer::ewma::{Cost, LeastLoaded, PeakEwma, cost};
use edgefront_proxy::balancer::maglev::{self, DEFAULT_TABLE_SIZE, Endpoint, Maglev};
use edgefront_proxy::balancer::rng::SplitMix64;
use edgefront_proxy::balancer::rr::RoundRobin;
use edgefront_proxy::balancer::{Balancer, Options, Policy};
use edgefront_proxy::endpoint::Endpoint as ClusterEndpoint;

/// An endpoint as the least-loaded policy sees it.
struct Load {
    latency: PeakEwma,
    in_flight: AtomicI64,
}

impl Cost for Load {
    fn cost(&self, now: Instant) -> f64 {
        cost(
            self.latency.latency(now),
            self.in_flight.load(Ordering::Relaxed),
        )
    }
}

const SIZES: [usize; 2] = [10, 100];

fn round_robin(c: &mut Criterion) {
    let mut g = c.benchmark_group("round_robin");
    for n in SIZES {
        let weights: Vec<u32> = (0..n).map(|i| 1 + (i % 5) as u32).collect();
        let rr = RoundRobin::new(&weights);
        let cands: Vec<usize> = (0..n).collect();
        g.bench_with_input(BenchmarkId::new("first", n), &n, |b, _| {
            b.iter(|| rr.pick(black_box(&cands), black_box(&[]), None))
        });
        g.bench_with_input(BenchmarkId::new("retry", n), &n, |b, _| {
            b.iter(|| rr.pick(black_box(&cands), black_box(&[n / 2]), None))
        });
    }
    g.finish();
}

fn peak_ewma(c: &mut Criterion) {
    let mut g = c.benchmark_group("peak_ewma");
    for n in SIZES {
        let now = Instant::now();
        let eps: Chunked<Load> = (0..n)
            .map(|i| {
                let latency = PeakEwma::new(now);
                latency.observe(Duration::from_micros(500 + 37 * i as u64), now);
                Load {
                    latency,
                    in_flight: AtomicI64::new((i % 7) as i64),
                }
            })
            .collect();
        let ll = LeastLoaded::new(
            eps,
            Arc::new(SplitMix64::new(n as u64)),
            MonotonicClock::shared(),
        );
        let cands: Vec<usize> = (0..n).collect();
        g.bench_with_input(BenchmarkId::new("first", n), &n, |b, _| {
            b.iter(|| ll.pick(black_box(&cands), black_box(&[]), None))
        });
        g.bench_with_input(BenchmarkId::new("retry", n), &n, |b, _| {
            b.iter(|| ll.pick(black_box(&cands), black_box(&[n / 2]), None))
        });
    }
    g.finish();
}

fn maglev_endpoints(n: usize) -> Vec<Endpoint> {
    (0..n)
        .map(|i| {
            Endpoint::new(
                format!("10.0.{}.{}:8080", i / 250, i % 250 + 1),
                1 + (i % 3) as u32,
            )
        })
        .collect()
}

fn maglev(c: &mut Criterion) {
    let mut g = c.benchmark_group("maglev");
    for n in SIZES {
        let m = Maglev::new(
            &maglev_endpoints(n),
            DEFAULT_TABLE_SIZE,
            Arc::new(SplitMix64::new(n as u64)),
        )
        .unwrap();
        let cands: Vec<usize> = (0..n).collect();
        let mut key = 0u64;
        g.bench_with_input(BenchmarkId::new("first", n), &n, |b, _| {
            b.iter(|| {
                key = key.wrapping_add(0x9e37_79b9_7f4a_7c15);
                m.pick(black_box(&cands), black_box(&[]), Some(key))
            })
        });
        g.bench_with_input(BenchmarkId::new("retry", n), &n, |b, _| {
            b.iter(|| {
                key = key.wrapping_add(0x9e37_79b9_7f4a_7c15);
                m.pick(black_box(&cands), black_box(&[n / 2]), Some(key))
            })
        });
        g.bench_with_input(BenchmarkId::new("populate", n), &n, |b, _| {
            b.iter(|| m.populate(black_box(&cands)))
        });
    }
    g.bench_function("hash_key", |b| {
        b.iter(|| maglev::hash_key(black_box(b"user-1234567")))
    });
    g.finish();
}

fn cluster(c: &mut Criterion) {
    let mut g = c.benchmark_group("cluster");
    for n in [1, 10, 100, 1000] {
        let epoch = Instant::now();
        // Nine in ten endpoints at priority 0, the rest backups at 1.
        let eps = (0..n).map(|i| {
            let priority = u32::from(i % 10 == 9);
            ClusterEndpoint::new(
                &format!("10.0.{}.{}:80", i / 250, i % 250 + 1),
                1,
                priority,
                epoch,
            )
        });
        let opts = Options::new(PolicyName::RoundRobin).rng(Arc::new(SplitMix64::new(n as u64)));
        let lb = Balancer::new(eps, opts).unwrap();
        g.bench_with_input(BenchmarkId::new("pick", n), &n, |b, _| {
            b.iter(|| lb.pick(black_box(None), black_box(&[])))
        });
    }
    g.finish();
}

criterion_group!(benches, round_robin, peak_ewma, maglev, cluster);
criterion_main!(benches);
