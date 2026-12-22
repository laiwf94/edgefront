//! A mirror's connection lease on the primaries' workers
//! (`ShadowConns::lease`, #98): the right to open a connection to an
//! endpoint taken and given back, with the endpoint alone in the map and
//! among 100, on one thread (`take_and_give_back`, the lease's own work)
//! and on two at once against the same endpoint (`contended`, as two
//! workers mirroring to one shadow do; the time is per lease on each
//! thread).
//!
//! `shadow_copy` sends whole copies over the loopback on a kept-alive
//! connection to a shadow on another thread, one at a time from a
//! current-thread runtime, as a worker sends them: a GET with no body
//! (`get`) and a POST with a 1 KiB body (`post_1k`). The time is the
//! sending thread's own CPU per copy (its schedstat), so it counts
//! everything the copy costs the worker: building and writing the
//! request, reading and parsing the answer, the tasks and wake-ups in
//! between and their system calls, but not the shadow's work.

use std::hint::black_box;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use bytes::Bytes;
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use edgefront_proxy::shadow::ShadowConns;
use http::Request;
use http_body_util::BodyExt;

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

/// The calling thread's CPU time so far, from its schedstat.
fn thread_cpu() -> Duration {
    let stat = std::fs::read_to_string("/proc/thread-self/schedstat").expect("schedstat");
    let ns = stat
        .split_ascii_whitespace()
        .next()
        .and_then(|n| n.parse().ok())
        .expect("a CPU time in nanoseconds");
    Duration::from_nanos(ns)
}

/// A shadow on its own thread answering every request on a connection
/// with a two-byte body, reading a body by its `Content-Length`.
fn shadow() -> Arc<str> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let addr: Arc<str> = Arc::from(listener.local_addr().expect("bound").to_string());
    std::thread::spawn(move || {
        use std::io::{Read, Write};
        for tcp in listener.incoming() {
            let Ok(mut tcp) = tcp else { return };
            let _ = tcp.set_nodelay(true);
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 16 << 10];
                loop {
                    let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
                        match tcp.read(&mut chunk) {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                        continue;
                    };
                    let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
                    let length: usize = head
                        .lines()
                        .find_map(|l| l.strip_prefix("content-length:"))
                        .map_or(0, |v| v.trim().parse().expect("a length"));
                    while buf.len() < end + 4 + length {
                        match tcp.read(&mut chunk) {
                            Ok(0) | Err(_) => return,
                            Ok(n) => buf.extend_from_slice(&chunk[..n]),
                        }
                    }
                    buf.drain(..end + 4 + length);
                    let ok = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok";
                    if tcp.write_all(ok).is_err() {
                        return;
                    }
                }
            });
        }
    });
    addr
}

fn copy(c: &mut Criterion) {
    let mut g = c.benchmark_group("shadow_copy");
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let addr = shadow();
    let conns = Arc::new(ShadowConns::new(4, Duration::from_secs(1), 0, None));
    let body = Bytes::from(vec![b'x'; 1024]);
    for (name, post) in [("get", false), ("post_1k", true)] {
        g.bench_function(name, |b| {
            b.iter_custom(|iters| {
                rt.block_on(async {
                    let start = thread_cpu();
                    for _ in 0..iters {
                        let lease = conns.lease(&addr).expect("room");
                        let req = Request::builder()
                            .header(http::header::HOST, "shadow")
                            .uri("/copy?n=1");
                        let req = if post {
                            req.method("POST")
                                .header(http::header::CONTENT_LENGTH, "1024")
                                .body(edgefront_core::body::full(body.clone()))
                        } else {
                            req.body(edgefront_core::body::empty())
                        }
                        .expect("a request");
                        let resp = lease.send(req).await.expect("the shadow answers");
                        let got = resp.into_body().collect().await.expect("a body");
                        black_box(got);
                    }
                    thread_cpu() - start
                })
            })
        });
    }
    g.finish();
}

criterion_group!(benches, lease, copy);
criterion_main!(benches);
