//! The HTTP JSON decision API's own cost per request, on one thread: the
//! body parsed by serde, decided on the bench targets' `ratelimit.yaml`
//! (a per-second limit on `remote_address`) for 100,000 clients asking in
//! turn, and the answer written as JSON, as `HttpApi::answer` does for
//! `POST /v1/decide` and, ten requests at a time, `/v1/decide/batch`. The
//! listener, HTTP and admission around it are the gRPC service's, measured
//! by `crates/edgefront-bench/scenarios/rls.toml`.
//!
//! Run with `cargo bench -p edgefront-limiter --bench http_api`.

use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use bytes::Bytes;
use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use edgefront_limiter::descriptor::{DescriptorConfig, DescriptorLimiter};
use edgefront_limiter::service::http_api::{BATCH_PATH, DECIDE_PATH, HttpApi};
use edgefront_limiter::service::rls::RateLimitService;
use http::Request;

const CLIENTS: u64 = 100_000;
const BATCH: usize = 10;

fn one(client: u64) -> String {
    format!(
        r#"{{"domain":"bench","descriptors":[{{"entries":[{{"key":"remote_address","value":"k{client}"}}]}}]}}"#
    )
}

fn post(path: &str, body: String) -> Request<Bytes> {
    Request::post(path)
        .header("content-type", "application/json")
        .body(Bytes::from(body))
        .unwrap()
}

fn bench(c: &mut Criterion) {
    let config = DescriptorConfig::load(
        &[(
            "ratelimit.yaml",
            include_str!("../../../bench/targets/edgefront-rls/ratelimit.yaml"),
        )],
        false,
    )
    .unwrap();
    // The clock moves one second every 100,000 requests, so every window
    // turns over as at the service's rate.
    let calls = Arc::new(AtomicU64::new(0));
    let clock = calls.clone();
    let api = HttpApi::new(
        RateLimitService::new(Arc::new(DescriptorLimiter::new(config, 1 << 20)))
            .with_clock(move || 1_700_000_000 + clock.load(Ordering::Relaxed) / CLIENTS),
    );
    let pick = |i: u64| i.wrapping_mul(2_654_435_761) % CLIENTS;
    let singles: Vec<Request<Bytes>> = (0..CLIENTS).map(|i| post(DECIDE_PATH, one(i))).collect();
    let batches: Vec<Request<Bytes>> = (0..CLIENTS / BATCH as u64)
        .map(|b| {
            let items: Vec<String> = (0..BATCH as u64)
                .map(|j| one(b * BATCH as u64 + j))
                .collect();
            post(
                BATCH_PATH,
                format!(r#"{{"requests":[{}]}}"#, items.join(",")),
            )
        })
        .collect();

    let mut group = c.benchmark_group("http_api");
    group.throughput(Throughput::Elements(1));
    let mut i = 0u64;
    group.bench_function("decide, 100k clients", |b| {
        b.iter(|| {
            let req = &singles[pick(i) as usize];
            i += 1;
            calls.fetch_add(1, Ordering::Relaxed);
            black_box(api.answer(black_box(req)).outcome)
        })
    });
    group.throughput(Throughput::Elements(BATCH as u64));
    let mut i = 0u64;
    group.bench_function("decide batch of 10, 100k clients", |b| {
        b.iter(|| {
            let req = &batches[(pick(i) % batches.len() as u64) as usize];
            i += 1;
            calls.fetch_add(BATCH as u64, Ordering::Relaxed);
            black_box(api.answer(black_box(req)).outcome)
        })
    });
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
