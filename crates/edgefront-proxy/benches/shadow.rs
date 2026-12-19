//! A mirror's connection lease on the primaries' workers
//! (`ShadowConns::lease`, #98): the right to open a connection to an
//! endpoint taken and given back, with the endpoint alone in the map and
//! among 100. Each lease takes the map's lock and looks the address up,
//! and giving the place back does both again. Single-threaded, so this is
//! the lease's own work without the lock's contention.

use std::hint::black_box;
use std::sync::Arc;
use std::time::Duration;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use edgefront_proxy::shadow::ShadowConns;

fn lease(c: &mut Criterion) {
    let mut g = c.benchmark_group("shadow_lease");
    for n in [1, 100] {
        let conns = Arc::new(ShadowConns::new(128, Duration::from_secs(1), 0, None));
        let addrs: Vec<Arc<str>> = (0..n)
            .map(|i| Arc::from(format!("10.0.{}.{}:8080", i / 250, i % 250 + 1)))
            .collect();
        // Every endpoint in the map before the measurement.
        for a in &addrs {
            drop(conns.lease(a));
        }
        let a = &addrs[n / 2];
        g.bench_with_input(BenchmarkId::new("take_and_give_back", n), &n, |b, _| {
            b.iter(|| drop(black_box(conns.lease(black_box(a)))))
        });
    }
    g.finish();
}

criterion_group!(benches, lease);
criterion_main!(benches);
