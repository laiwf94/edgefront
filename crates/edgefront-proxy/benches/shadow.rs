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
//! `floor_get` and `floor_post_1k` send the same bytes and read the same
//! answer on a blocking socket with no runtime and no parsing: the
//! kernel's part of a copy, its loopback write, read and wake-ups, which
//! on loopback include waking the shadow's thread on its CPU.
//! `floor_get_busy_shadow` does the same against a shadow that spins
//! instead of sleeping, so the difference is that wake-up.
//! `get_busy_shadow` sends whole copies to that spinning shadow, so
//! `get_busy_shadow` less `floor_get_busy_shadow` is the proxy's own part
//! of a copy with no shadow's wake-up on either side: the copy's code,
//! the runtime's and its `epoll_wait`, which a blocking socket does not
//! need.
//!
//! `get_pipelined/k` gathers `k` GETs and sends them pipelined in one
//! write on one lease (`Lease::pipeline`), and `floor_get_pipelined/k`
//! writes the same `k` requests on a blocking socket: the time is per
//! copy, so it shows what gathering copies to one endpoint leaves of a
//! copy's cost, when `k` copies share the write, the read and the
//! wake-ups on both sides.
//!
//! `mirror_copy` tees GETs through a route's [`Mirror`] to the same
//! shadow at 5,000 a second, every one mirrored, as the 100% fast-shadow
//! scenario of docs/benchmarks/mirroring.md sends them, on one
//! current-thread runtime: `alone` sends each copy on its own lease,
//! `gathered_8_1ms` gathers them per endpoint (`mirror.batch`, at most 8
//! copies, a 1 ms window) and sends each batch pipelined on one lease, and
//! `none` tees the same requests with nothing mirrored. The time is the
//! thread's CPU per request, so a copy's proxy CPU is `alone` or
//! `gathered_8_1ms` less `none`. The runtime's timers tick in
//! milliseconds, so the requests come five to a tick.

use std::hint::black_box;
use std::sync::{Arc, Barrier};
use std::time::{Duration, Instant};

use bytes::Bytes;
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use edgefront_proxy::balancer::rng::SplitMix64;
use edgefront_proxy::mirror::{Mirror, MirrorPolicy};
use edgefront_proxy::shadow::{Batching, Copies, ShadowConns, ShadowTarget};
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
                    if tcp.write_all(ANSWER).is_err() {
                        return;
                    }
                }
            });
        }
    });
    addr
}

/// The answer both shadows give.
const ANSWER: &[u8] = b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok";

/// Writes `req` and reads the shadow's answer, blocking.
fn round_trip(tcp: &mut std::net::TcpStream, req: &[u8], buf: &mut [u8]) {
    use std::io::{Read, Write};
    tcp.write_all(req).expect("written");
    let mut got = 0;
    while got < ANSWER.len() {
        match tcp.read(&mut buf[got..ANSWER.len()]) {
            Ok(0) | Err(_) => panic!("the shadow closed"),
            Ok(n) => got += n,
        }
    }
    black_box(&buf);
}

/// A shadow that never sleeps: one connection, read without blocking in a
/// spin, `request_len` bytes at a time, each answered with [`ANSWER`].
/// It spins until the connection closes.
fn busy_shadow(request_len: usize) -> Arc<str> {
    use std::io::{ErrorKind, Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let addr: Arc<str> = Arc::from(listener.local_addr().expect("bound").to_string());
    std::thread::spawn(move || {
        let Ok((mut tcp, _)) = listener.accept() else {
            return;
        };
        let _ = tcp.set_nodelay(true);
        tcp.set_nonblocking(true).expect("nonblocking");
        let mut buf = vec![0u8; request_len];
        let mut got = 0;
        loop {
            match tcp.read(&mut buf[got..]) {
                Ok(0) => return,
                Ok(n) => got += n,
                Err(e) if e.kind() == ErrorKind::WouldBlock => std::hint::spin_loop(),
                Err(_) => return,
            }
            if got == request_len {
                got = 0;
                let mut out = ANSWER;
                while !out.is_empty() {
                    match tcp.write(out) {
                        Ok(n) => out = &out[n..],
                        Err(e) if e.kind() == ErrorKind::WouldBlock => std::hint::spin_loop(),
                        Err(_) => return,
                    }
                }
            }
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
    let get = b"GET /copy?n=1 HTTP/1.1\r\nhost: shadow\r\n\r\n".to_vec();
    // Its own connection pool: the spinning shadow takes one connection.
    let busy_conns = Arc::new(ShadowConns::new(1, Duration::from_secs(1), 0, None));
    let busy_copies = busy_shadow(get.len());
    for (name, post, conns, addr) in [
        ("get", false, &conns, &addr),
        ("post_1k", true, &conns, &addr),
        ("get_busy_shadow", false, &busy_conns, &busy_copies),
    ] {
        g.bench_function(name, |b| {
            b.iter_custom(|iters| {
                rt.block_on(async {
                    let start = thread_cpu();
                    for _ in 0..iters {
                        let lease = conns.lease(addr).expect("room");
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
    // Whole copies gathered `k` at a time and sent pipelined on one
    // lease (`Lease::pipeline`), per copy: what gathering leaves of
    // `get`, against `floor_get_pipelined` below.
    for k in [1usize, 2, 4, 8, 16] {
        g.bench_with_input(BenchmarkId::new("get_pipelined", k), &k, |b, &k| {
            let mut copies = Copies::new();
            b.iter_custom(|iters| {
                let batches = iters.div_ceil(k as u64);
                rt.block_on(async {
                    let start = thread_cpu();
                    for _ in 0..batches {
                        copies.clear();
                        for _ in 0..k {
                            let req = Request::builder()
                                .header(http::header::HOST, "shadow")
                                .uri("/copy?n=1")
                                .body(Bytes::new())
                                .expect("a request");
                            copies.push(&req).expect("a copy");
                        }
                        let lease = conns.lease(&addr).expect("room");
                        let got = lease.pipeline(&copies).await.expect("the shadow answers");
                        assert_eq!(got.answered.len(), k);
                        black_box(got);
                    }
                    (thread_cpu() - start).mul_f64(iters as f64 / (batches * k as u64) as f64)
                })
            })
        });
    }
    // The floor under a copy: the same request bytes written and the same
    // answer read on a blocking socket, with no runtime and no parsing, so
    // what is left is the kernel's: the loopback write and read, the
    // sender's sleep and wake-up, and on loopback the shadow's receive
    // work and the wake-up of its thread, which run on the sender's CPU.
    // Against a shadow that spins on its socket instead of sleeping
    // (`floor_get_busy_shadow`), no wake-up of the shadow is needed.
    let mut post =
        b"POST /copy?n=1 HTTP/1.1\r\nhost: shadow\r\ncontent-length: 1024\r\n\r\n".to_vec();
    post.extend_from_slice(&body);
    let busy = busy_shadow(get.len());
    for (name, to, req) in [
        ("floor_get", &addr, get.clone()),
        ("floor_post_1k", &addr, post),
        ("floor_get_busy_shadow", &busy, get),
    ] {
        let mut tcp = std::net::TcpStream::connect(&**to).expect("the shadow");
        tcp.set_nodelay(true).expect("nodelay");
        g.bench_function(name, |b| {
            b.iter_custom(|iters| {
                let mut buf = [0u8; 256];
                let start = thread_cpu();
                for _ in 0..iters {
                    round_trip(&mut tcp, &req, &mut buf);
                }
                thread_cpu() - start
            })
        });
    }
    // The same floor with `k` GETs pipelined in one write and their `k`
    // answers read back, per copy: what gathering copies to one endpoint
    // would leave of the kernel's part, the write, read and both
    // wake-ups shared by `k` copies.
    let one = b"GET /copy?n=1 HTTP/1.1\r\nhost: shadow\r\n\r\n";
    for k in [1usize, 2, 4, 8, 16] {
        let req = one.repeat(k);
        let mut tcp = std::net::TcpStream::connect(&*addr).expect("the shadow");
        tcp.set_nodelay(true).expect("nodelay");
        g.bench_with_input(BenchmarkId::new("floor_get_pipelined", k), &k, |b, &k| {
            b.iter_custom(|iters| {
                let mut buf = vec![0u8; ANSWER.len() * k];
                let batches = iters.div_ceil(k as u64);
                let start = thread_cpu();
                for _ in 0..batches {
                    pipelined_trip(&mut tcp, &req, &mut buf);
                }
                // Scaled to `iters` copies, so the time reads per copy as
                // the other cases' does.
                (thread_cpu() - start).mul_f64(iters as f64 / (batches * k as u64) as f64)
            })
        });
    }
    g.finish();
}

/// Writes `req`, several requests, in one write and reads as many
/// answers as `buf` holds, blocking.
fn pipelined_trip(tcp: &mut std::net::TcpStream, req: &[u8], buf: &mut [u8]) {
    use std::io::{Read, Write};
    tcp.write_all(req).expect("written");
    let mut got = 0;
    while got < buf.len() {
        match tcp.read(&mut buf[got..]) {
            Ok(0) | Err(_) => panic!("the shadow closed"),
            Ok(n) => got += n,
        }
    }
    black_box(&buf);
}

/// Requests a second in `mirror_copy`.
const RATE: u64 = 5_000;

fn mirror_copy(c: &mut Criterion) {
    let mut g = c.benchmark_group("mirror_copy");
    // Each request takes 200 µs of wall time whatever its CPU, so the
    // samples are few and short.
    g.sample_size(10)
        .warm_up_time(Duration::from_millis(200))
        .measurement_time(Duration::from_secs(5));
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let addr = shadow();
    let gathered = Batching {
        max_batch: 8,
        window: Duration::from_millis(1),
    };
    for (name, sample, batching) in [
        ("none", 0, None),
        ("alone", 1_000_000, None),
        ("gathered_8_1ms", 1_000_000, Some(gathered)),
    ] {
        let conns = Arc::new(
            ShadowConns::new(128, Duration::from_secs(1), 0, None).with_batching(batching),
        );
        let target = Arc::new(ShadowTarget::new(Arc::clone(&conns), Arc::clone(&addr)));
        let policy = MirrorPolicy {
            sample_per_million: sample,
            ..MirrorPolicy::default()
        };
        let mirror = Mirror::new(policy, target, Arc::new(SplitMix64::new(1))).expect("a policy");
        g.bench_function(name, |b| {
            b.iter_custom(|iters| {
                rt.block_on(async {
                    let mut tick = tokio::time::interval(Duration::from_micros(1_000_000 / RATE));
                    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Burst);
                    let start = thread_cpu();
                    for n in 0..iters {
                        tick.tick().await;
                        let req = Request::builder()
                            .uri(if n % 2 == 0 { "/copy?n=1" } else { "/copy?n=2" })
                            .header(http::header::HOST, "app.example.com")
                            .header("x-request-id", "0123456789abcdef")
                            .body(http_body_util::Empty::<Bytes>::new())
                            .expect("a request");
                        black_box(mirror.tee(req));
                    }
                    // Every copy answered before the time is taken.
                    while mirror.in_flight() > 0 {
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                    thread_cpu() - start
                })
            })
        });
        let counts = mirror.stats().counts();
        assert_eq!(
            (
                counts.refused,
                counts.overflow,
                counts.failed,
                counts.lost,
                counts.timed_out
            ),
            (0, 0, 0, 0, 0),
            "{name}: {counts:?}"
        );
        assert_eq!(counts.answered, counts.started, "{name}: {counts:?}");
        let batches = conns.counts().batches;
        if batches > 0 {
            println!(
                "mirror_copy/{name}: {} copies in {batches} batches, {:.2} a batch",
                counts.gathered,
                counts.gathered as f64 / batches as f64
            );
        }
    }
    g.finish();
}

criterion_group!(benches, lease, copy, mirror_copy);
criterion_main!(benches);
