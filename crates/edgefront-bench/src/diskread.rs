//! Disk read throughput of a cache node: how many bytes a second it serves
//! when every hit is read from its disks, for the multi-disk scaling
//! benchmark (`bench/disk-read.sh`, docs/benchmarks/disk-read.md).
//!
//! The objects are `GET /obj/<size>/d<i>` for `i` in `1..=objects`, all of
//! one size, served by the benchmark origin ([`crate::origin`]).
//!
//! - [`fill`] asks for each object once, in order, on one connection, so
//!   the node stores them at the pace its disks take them; a node that
//!   skips a write when a disk's queue is full is never given a reason to.
//! - [`measure`] keeps `streams` requests on the wire, each stream on an
//!   HTTP/1.1 connection of its own sending its next request as soon as
//!   the last is answered: the most the node serves at that concurrency.
//!   Each request asks for an object drawn uniformly at random, so every
//!   disk gets its share of the reads and no object is hotter than another.
//!   After the warm-up, the requests that complete within the measured
//!   window are counted, with their body bytes and latency, and whether
//!   the node answered them from its cache (`Cache-Status: ...; hit`).
//!
//! [`Scaling::new`] compares a run on one disk with a run on several: the
//! ratio of their hit bytes per second.

use std::net::SocketAddr;
use std::time::Duration;

use bytes::Bytes;
use http::{Request, StatusCode, header};
use http_body_util::{BodyExt, Empty};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use tokio::net::TcpStream;
use tokio::time::Instant;

use crate::histogram::{DEFAULT_HIGHEST, Histogram};

/// The path of object `i` of `size` bytes.
pub fn path(size: u64, i: u64) -> String {
    format!("/obj/{size}/d{i}")
}

/// Whether a `Cache-Status` value says the cache answered: one of its
/// parameters is `hit` (`edgefront; hit; ttl=3599`).
pub fn is_hit(cache_status: &str) -> bool {
    cache_status
        .split(';')
        .skip(1)
        .any(|p| p.trim().eq_ignore_ascii_case("hit"))
}

/// What one request came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// A 200 with the whole body: whether it was a hit, and the bytes.
    Ok { hit: bool, bytes: u64 },
    /// Any other status, or a body of the wrong length.
    Bad,
}

/// One HTTP/1.1 connection, opened again after a failure.
struct Conn {
    addr: SocketAddr,
    sender: Option<http1::SendRequest<Empty<Bytes>>>,
}

impl Conn {
    fn new(addr: SocketAddr) -> Self {
        Conn { addr, sender: None }
    }

    /// `GET path`, expecting `size` bytes. An error is a failed
    /// connection, which is dropped so the next request opens another.
    async fn get(&mut self, path: &str, size: u64) -> Result<Answer, String> {
        let result = self.exchange(path, size).await;
        if result.is_err() {
            self.sender = None;
        }
        result
    }

    async fn exchange(&mut self, path: &str, size: u64) -> Result<Answer, String> {
        if self.sender.is_none() {
            let stream = TcpStream::connect(self.addr)
                .await
                .map_err(|e| format!("connect to {}: {e}", self.addr))?;
            let _ = stream.set_nodelay(true);
            let (sender, connection) = http1::handshake(TokioIo::new(stream))
                .await
                .map_err(|e| format!("handshake with {}: {e}", self.addr))?;
            tokio::spawn(connection);
            self.sender = Some(sender);
        }
        let sender = self.sender.as_mut().expect("opened above");
        sender
            .ready()
            .await
            .map_err(|e| format!("connection to {}: {e}", self.addr))?;
        let request = Request::get(path)
            .header(header::HOST, self.addr.to_string())
            .body(Empty::<Bytes>::new())
            .map_err(|e| format!("GET {path}: {e}"))?;
        let response = sender
            .send_request(request)
            .await
            .map_err(|e| format!("GET {path}: {e}"))?;
        let ok = response.status() == StatusCode::OK;
        let hit = response
            .headers()
            .get("cache-status")
            .and_then(|v| v.to_str().ok())
            .is_some_and(is_hit);
        let mut body = response.into_body();
        let mut bytes = 0u64;
        while let Some(frame) = body.frame().await {
            let frame = frame.map_err(|e| format!("GET {path}: {e}"))?;
            if let Some(data) = frame.data_ref() {
                bytes += data.len() as u64;
            }
        }
        Ok(if ok && bytes == size {
            Answer::Ok { hit, bytes }
        } else {
            Answer::Bad
        })
    }
}

/// What [`fill`] did.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Fill {
    /// Objects asked for.
    pub objects: u64,
    /// Answered 200 with the whole body.
    pub ok: u64,
    /// Of those, answered from the cache (already stored).
    pub hits: u64,
    /// Answered otherwise, or not at all.
    pub errors: u64,
    pub seconds: f64,
}

/// Asks for objects `1..=objects` of `size` bytes once each, in order, on
/// one connection; a request that fails is not retried, and counts as an
/// error. Each request may take `timeout`.
pub async fn fill(
    addr: SocketAddr,
    objects: u64,
    size: u64,
    timeout: Duration,
) -> Result<Fill, String> {
    let start = Instant::now();
    let mut conn = Conn::new(addr);
    let mut out = Fill {
        objects,
        ..Fill::default()
    };
    for i in 1..=objects {
        match tokio::time::timeout(timeout, conn.get(&path(size, i), size)).await {
            Ok(Ok(Answer::Ok { hit, .. })) => {
                out.ok += 1;
                out.hits += u64::from(hit);
            }
            Ok(Ok(Answer::Bad) | Err(_)) => out.errors += 1,
            Err(_) => {
                conn.sender = None;
                out.errors += 1;
            }
        }
    }
    out.seconds = start.elapsed().as_secs_f64();
    Ok(out)
}

/// How [`measure`] loads the node.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Objects `1..=objects` are asked for.
    pub objects: u64,
    /// Each object's body length.
    pub size: u64,
    /// Requests kept on the wire, one connection each.
    pub streams: usize,
    /// Run before the measured window; nothing in it is counted.
    pub warmup: Duration,
    /// The measured window.
    pub duration: Duration,
    /// Seeds which objects each stream asks for.
    pub seed: u64,
    /// The longest one request may take before it counts as an error.
    pub timeout: Duration,
}

/// What [`measure`] saw in the measured window.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Measure {
    pub objects: u64,
    pub object_bytes: u64,
    pub streams: usize,
    /// The measured window, in seconds.
    pub seconds: f64,
    /// Requests answered 200 with the whole body.
    pub ok: u64,
    /// Of those, answered from the cache.
    pub hits: u64,
    /// Requests answered otherwise, timed out or whose connection failed.
    pub errors: u64,
    /// Body bytes of the hits.
    pub hit_bytes: u64,
    /// Hit bytes per second: the figure the scaling ratio is taken from.
    pub hit_bytes_per_sec: f64,
    /// Answered requests per second.
    pub requests_per_sec: f64,
    /// Latency of the answered requests, in microseconds.
    pub p50_us: f64,
    pub p99_us: f64,
    pub max_us: f64,
}

/// The object stream `stream`'s `n`th request asks for: uniform over
/// `1..=objects`, from SplitMix64 of the seed, stream and count.
fn pick(seed: u64, stream: u64, n: u64, objects: u64) -> u64 {
    let mut z = seed
        .wrapping_add(stream.wrapping_mul(0xD1B5_4A32_D192_ED03))
        .wrapping_add(n.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^= z >> 31;
    // Multiply-shift: uniform enough for any object count below 2^32.
    ((u128::from(z) * u128::from(objects)) >> 64) as u64 + 1
}

/// One stream's counts.
#[derive(Default)]
struct Tally {
    ok: u64,
    hits: u64,
    errors: u64,
    hit_bytes: u64,
    latency: Option<Histogram>,
}

/// Loads the node at `addr` as `settings` says and reports the measured
/// window. Fails when no request at all could be made.
pub async fn measure(addr: SocketAddr, settings: &Settings) -> Result<Measure, String> {
    if settings.objects == 0 || settings.streams == 0 || settings.duration.is_zero() {
        return Err("objects, streams and duration must be positive".into());
    }
    let begin = Instant::now() + Duration::from_millis(50);
    let from = begin + settings.warmup;
    let until = from + settings.duration;
    let mut tasks = Vec::with_capacity(settings.streams);
    for stream in 0..settings.streams {
        let s = settings.clone();
        tasks.push(tokio::spawn(async move {
            let mut conn = Conn::new(addr);
            let mut tally = Tally {
                latency: Some(Histogram::new(DEFAULT_HIGHEST)),
                ..Tally::default()
            };
            tokio::time::sleep_until(begin).await;
            let mut n = 0u64;
            let mut last_error = None;
            while Instant::now() < until {
                let object = pick(s.seed, stream as u64, n, s.objects);
                n += 1;
                let sent = Instant::now();
                let answer =
                    match tokio::time::timeout(s.timeout, conn.get(&path(s.size, object), s.size))
                        .await
                    {
                        Ok(Ok(answer)) => Some(answer),
                        Ok(Err(e)) => {
                            last_error = Some(e);
                            None
                        }
                        Err(_) => {
                            conn.sender = None;
                            last_error = Some(format!("no answer within {:?}", s.timeout));
                            None
                        }
                    };
                let done = Instant::now();
                if done < from || done > until {
                    continue;
                }
                match answer {
                    Some(Answer::Ok { hit, bytes }) => {
                        tally.ok += 1;
                        if hit {
                            tally.hits += 1;
                            tally.hit_bytes += bytes;
                        }
                        if let Some(h) = tally.latency.as_mut() {
                            h.record_duration(done - sent);
                        }
                    }
                    Some(Answer::Bad) | None => tally.errors += 1,
                }
            }
            (tally, last_error)
        }));
    }
    let mut total = Tally::default();
    let mut latency = Histogram::new(DEFAULT_HIGHEST);
    let mut last_error = None;
    for task in tasks {
        let (tally, error) = task.await.map_err(|e| e.to_string())?;
        total.ok += tally.ok;
        total.hits += tally.hits;
        total.errors += tally.errors;
        total.hit_bytes += tally.hit_bytes;
        if let Some(h) = tally.latency {
            latency.merge(&h);
        }
        last_error = error.or(last_error);
    }
    if total.ok == 0 {
        return Err(format!(
            "no request to {addr} was answered: {}",
            last_error.unwrap_or_else(|| "none completed in the window".into())
        ));
    }
    let seconds = settings.duration.as_secs_f64();
    let us = |q: f64| latency.value_at_quantile(q) as f64 / 1e3;
    Ok(Measure {
        objects: settings.objects,
        object_bytes: settings.size,
        streams: settings.streams,
        seconds,
        ok: total.ok,
        hits: total.hits,
        errors: total.errors,
        hit_bytes: total.hit_bytes,
        hit_bytes_per_sec: total.hit_bytes as f64 / seconds,
        requests_per_sec: total.ok as f64 / seconds,
        p50_us: us(0.5),
        p99_us: us(0.99),
        max_us: latency.max() as f64 / 1e3,
    })
}

/// One disk against several: the same workload's measures and the ratio
/// of their hit throughput.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Scaling {
    /// Disks of the second run.
    pub disks: u32,
    pub one: Measure,
    pub many: Measure,
    /// `many.hit_bytes_per_sec / one.hit_bytes_per_sec`.
    pub ratio: f64,
}

impl Scaling {
    /// Compares two runs of the same workload. They must ask for the same
    /// objects at the same concurrency.
    pub fn new(disks: u32, one: Measure, many: Measure) -> Result<Scaling, String> {
        if (one.objects, one.object_bytes, one.streams)
            != (many.objects, many.object_bytes, many.streams)
        {
            return Err(format!(
                "the runs differ: {} objects of {} B at {} streams against {} of {} B at {}",
                one.objects,
                one.object_bytes,
                one.streams,
                many.objects,
                many.object_bytes,
                many.streams
            ));
        }
        if one.hit_bytes_per_sec <= 0.0 {
            return Err("the one-disk run served no hits".into());
        }
        let ratio = many.hit_bytes_per_sec / one.hit_bytes_per_sec;
        Ok(Scaling {
            disks,
            one,
            many,
            ratio,
        })
    }

    /// A Markdown table of both runs and the ratio.
    pub fn markdown(&self) -> String {
        let row = |name: String, m: &Measure| {
            format!(
                "| {name} | {:.1} | {:.0} | {:.2}% | {} | {:.1} | {:.1} |\n",
                m.hit_bytes_per_sec / (1024.0 * 1024.0),
                m.requests_per_sec,
                if m.ok == 0 {
                    0.0
                } else {
                    100.0 * m.hits as f64 / m.ok as f64
                },
                m.errors,
                m.p50_us / 1e3,
                m.p99_us / 1e3,
            )
        };
        let mut out = String::from(
            "| Disks | Hit MiB/s | Requests/s | Hits | Errors | p50 ms | p99 ms |\n\
             |---|---|---|---|---|---|---|\n",
        );
        out += &row("1".into(), &self.one);
        out += &row(self.disks.to_string(), &self.many);
        out += &format!(
            "\n{} disks serve {:.2} times the hit bytes per second of one.\n",
            self.disks, self.ratio
        );
        out
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::convert::Infallible;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    use http::Response;
    use http_body_util::Full;
    use hyper::body::Incoming;
    use hyper::server::conn::http1 as server;
    use hyper::service::service_fn;
    use tokio::net::TcpListener;

    use super::*;

    #[test]
    fn reads_hits_from_cache_status() {
        assert!(is_hit("edgefront; hit; ttl=3599"));
        assert!(is_hit("edgefront;hit"));
        assert!(!is_hit("edgefront; fwd=miss; stored"));
        assert!(!is_hit("hit"));
        assert!(!is_hit(""));
    }

    #[test]
    fn picks_every_object_about_as_often() {
        let objects = 64;
        let mut counts = vec![0u64; objects as usize + 1];
        for stream in 0..8 {
            for n in 0..8_000 {
                let o = pick(7, stream, n, objects);
                assert!((1..=objects).contains(&o));
                counts[o as usize] += 1;
            }
        }
        // 1,000 expected each; five standard deviations is about 160.
        for &c in &counts[1..] {
            assert!((840..=1_160).contains(&c), "{counts:?}");
        }
        // Another seed, other picks; the same seed, the same ones.
        assert_ne!(
            (0..32).map(|n| pick(1, 0, n, 1 << 20)).collect::<Vec<_>>(),
            (0..32).map(|n| pick(2, 0, n, 1 << 20)).collect::<Vec<_>>()
        );
        assert_eq!(pick(3, 1, 5, 1000), pick(3, 1, 5, 1000));
    }

    /// A cache stand-in: answers `/obj/<size>/d<i>` with `size` bytes, a
    /// miss the first time a path is asked for and a hit after, holding
    /// each answer `delay`. An object of 777 bytes is answered short.
    struct Fake {
        addr: SocketAddr,
        requests: Arc<AtomicU64>,
    }

    async fn fake(delay: Duration) -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let requests = Arc::new(AtomicU64::new(0));
        let seen = Arc::new(std::sync::Mutex::new(HashSet::new()));
        let counter = Arc::clone(&requests);
        tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                let seen = Arc::clone(&seen);
                let counter = Arc::clone(&counter);
                tokio::spawn(async move {
                    let service = service_fn(move |req: Request<Incoming>| {
                        let seen = Arc::clone(&seen);
                        let counter = Arc::clone(&counter);
                        async move {
                            counter.fetch_add(1, Ordering::Relaxed);
                            tokio::time::sleep(delay).await;
                            let path = req.uri().path().to_owned();
                            let size: usize = path.split('/').nth(2).unwrap().parse().unwrap();
                            let len = if size == 777 { size / 2 } else { size };
                            let hit = !seen.lock().unwrap().insert(path);
                            let status = if hit {
                                "edgefront; hit; ttl=3599"
                            } else {
                                "edgefront; fwd=miss; stored"
                            };
                            Ok::<_, Infallible>(
                                Response::builder()
                                    .header("cache-status", status)
                                    .body(Full::new(Bytes::from(vec![b'x'; len])))
                                    .unwrap(),
                            )
                        }
                    });
                    let _ = server::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        Fake { addr, requests }
    }

    #[tokio::test]
    async fn fill_asks_for_each_object_once_in_order() {
        let node = fake(Duration::ZERO).await;
        let first = fill(node.addr, 50, 1000, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(
            (first.objects, first.ok, first.hits, first.errors),
            (50, 50, 0, 0)
        );
        let again = fill(node.addr, 50, 1000, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!((again.ok, again.hits), (50, 50));
        assert_eq!(node.requests.load(Ordering::Relaxed), 100);
    }

    #[tokio::test]
    async fn fill_counts_an_unreachable_node_as_errors() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let out = fill(addr, 3, 10, Duration::from_secs(1)).await.unwrap();
        assert_eq!((out.ok, out.errors), (0, 3));
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn measure_keeps_the_streams_busy_and_counts_the_window() {
        // 8 streams, each answer held 10 ms: about 800 a second.
        let node = fake(Duration::from_millis(10)).await;
        fill(node.addr, 20, 4096, Duration::from_secs(5))
            .await
            .unwrap();
        let settings = Settings {
            objects: 20,
            size: 4096,
            streams: 8,
            warmup: Duration::from_millis(200),
            duration: Duration::from_secs(1),
            seed: 1,
            timeout: Duration::from_secs(5),
        };
        let m = measure(node.addr, &settings).await.unwrap();
        assert_eq!((m.hits, m.errors), (m.ok, 0), "{m:?}");
        assert_eq!(m.hit_bytes, m.hits * 4096);
        // One stream alone would make at most 100: the streams overlap.
        assert!((300..=820).contains(&m.ok), "{m:?}");
        assert!((m.hit_bytes_per_sec - m.hit_bytes as f64).abs() < 1e-6);
        assert!(m.p50_us >= 10_000.0 && m.p99_us < 200_000.0, "{m:?}");
        // The warm-up's requests were made but not counted.
        assert!(node.requests.load(Ordering::Relaxed) > 20 + m.ok);
    }

    #[tokio::test]
    async fn measure_counts_misses_and_short_bodies_apart() {
        let node = fake(Duration::from_millis(1)).await;
        let mut settings = Settings {
            objects: 100_000,
            size: 512,
            streams: 2,
            warmup: Duration::ZERO,
            duration: Duration::from_millis(300),
            seed: 9,
            timeout: Duration::from_secs(5),
        };
        // Nothing filled, so nearly every request is a first ask: a miss.
        let m = measure(node.addr, &settings).await.unwrap();
        assert!(m.ok > 0 && m.hits * 10 < m.ok, "{m:?}");
        assert_eq!(m.hit_bytes, m.hits * 512);
        // A body shorter than the size asked for is an error, and a run
        // with nothing answered fails.
        settings.size = 777;
        let err = measure(node.addr, &settings).await.unwrap_err();
        assert!(err.contains("none completed"), "{err}");
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let gone = listener.local_addr().unwrap();
        drop(listener);
        settings.size = 512;
        let err = measure(gone, &settings).await.unwrap_err();
        assert!(err.contains("connect"), "{err}");
    }

    fn run(hit_mib: f64) -> Measure {
        Measure {
            objects: 100,
            object_bytes: 65536,
            streams: 32,
            seconds: 10.0,
            ok: 100,
            hits: 99,
            errors: 1,
            hit_bytes: 0,
            hit_bytes_per_sec: hit_mib * 1024.0 * 1024.0,
            requests_per_sec: hit_mib * 16.0,
            p50_us: 2_000.0,
            p99_us: 9_500.0,
            max_us: 12_000.0,
        }
    }

    #[test]
    fn scaling_is_the_ratio_of_hit_throughput() {
        let s = Scaling::new(4, run(16.0), run(60.0)).unwrap();
        assert!((s.ratio - 3.75).abs() < 1e-9);
        let md = s.markdown();
        assert!(
            md.contains("| 1 | 16.0 | 256 | 99.00% | 1 | 2.0 | 9.5 |"),
            "{md}"
        );
        assert!(md.contains("| 4 | 60.0 |"), "{md}");
        assert!(md.contains("4 disks serve 3.75 times"), "{md}");
        let mut other = run(60.0);
        other.streams = 16;
        assert!(Scaling::new(4, run(16.0), other).is_err());
        assert!(Scaling::new(4, run(0.0), run(60.0)).is_err());
    }
}
