//! A mirror's connection lease on the primaries' workers
//! (`ShadowConns::lease`, #98): the right to open a connection to an
//! endpoint taken and given back, with the endpoint alone in the map and
//! among 100, on one thread (`take_and_give_back`, the lease's own work)
//! and on two at once against the same endpoint (`contended`, as two
//! workers mirroring to one shadow do; the time is per lease on each
//! thread).

use std::hint::black_box;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use edgefront_proxy::shadow::ShadowConns;

fn endpoints(n: usize) -> (Arc<ShadowConns>, Vec<Arc<str>>) {
    let conns = Arc::new(ShadowConns::new(128, Duration::from_secs(1), 0, None));
    let addrs: Vec<Arc<str>> = (0..n)
        .map(|i| Arc::from(format!("10.0.{}.{}:8080", i / 250, i % 250 + 1)))
        .collect();
    // Every endpoint in the map before the measurement.
    for a in &addrs {
        drop(conns.lease(a));
    }
    (conns, addrs)
}

fn lease(c: &mut Criterion) {
    let mut g = c.benchmark_group("shadow_lease");
    for n in [1, 100] {
        let (conns, addrs) = endpoints(n);
        let a = &addrs[n / 2];
        g.bench_with_input(BenchmarkId::new("take_and_give_back", n), &n, |b, _| {
            b.iter(|| drop(black_box(conns.lease(black_box(a)))))
        });
    }
    let (conns, addrs) = endpoints(1);
    g.bench_function(BenchmarkId::new("contended", 2), |b| {
        b.iter_custom(|iters| {
            let start = Arc::new(Barrier::new(2));
            let other = {
                let (conns, a, start) = (
                    Arc::clone(&conns),
                    Arc::clone(&addrs[0]),
                    Arc::clone(&start),
                );
                std::thread::spawn(move || {
                    start.wait();
                    for _ in 0..iters {
                        drop(black_box(conns.lease(black_box(&a))));
                    }
                })
            };
            start.wait();
            let t = Instant::now();
            for _ in 0..iters {
                drop(black_box(conns.lease(black_box(&addrs[0]))));
            }
            let took = t.elapsed();
            other.join().expect("the other thread leases");
            took
        })
    });
    g.finish();
}

criterion_group!(benches, lease);
criterion_main!(benches);
