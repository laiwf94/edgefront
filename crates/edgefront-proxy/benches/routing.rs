//! Route lookup through [`RouteTree`] at 100, 1,000 and 10,000 mixed
//! routes, a tenth of them regex paths (docs/benchmarks/routing.md).
//!
//! Two measurements per table size:
//!
//! - **criterion** (`routing/<n>`): the mean time of one lookup over a
//!   rotating stream of 4,096 mixed requests, host normalisation included.
//! - **latency**: after criterion, each of 1,000,000 lookups from the same
//!   stream timed on its own with [`Instant`], printed as p50, p99, p99.9
//!   and max. The timer's own cost, measured the same way around nothing,
//!   is printed beside it and not subtracted, so the percentiles are an
//!   upper bound, and broken down by the kind of route each request was
//!   drawn for. With `ROUTING_LATENCY_OUT=<dir>` each size's percentiles
//!   are also written to `<dir>/routing-<n>.json` (cargo runs benchmarks
//!   from the crate's directory, so give an absolute path).
//!
//! Every request in the stream is first routed by the tree and by a linear
//! first-match over its virtual host's routes, and the two must agree, so
//! the benchmark only times right answers.

use std::hint::black_box;
use std::time::{Duration, Instant};

use criterion::{Criterion, criterion_group};
use edgefront_proxy::route::matcher::{
    HeaderMatcher, MethodMatcher, PathKind, PathMatcher, QueryMatcher, RequestMatch, RequestView,
    StringMatcher, ValueTest,
};
use edgefront_proxy::route::tree::RouteTree;
use http::{HeaderMap, HeaderValue, Method};

/// The table sizes the roadmap names.
const SIZES: [usize; 3] = [100, 1_000, 10_000];
/// Requests in the rotating stream: a power of two, for the index mask.
const STREAM: usize = 4_096;
/// Lookups timed one at a time per size in the latency pass.
const TIMED: usize = 1_000_000;
/// The share of requests that match no route but their host's fallback,
/// in percent.
const MISS_PERCENT: u64 = 5;

/// splitmix64: a fixed, seeded stream, so every run builds the same table.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// One generated route: its host pattern, conditions, and a request that
/// it was built to match (the tree may still pick an earlier route).
struct Generated {
    host: String,
    matcher: RequestMatch,
    request: Request,
}

/// The kinds of route a request was drawn for, in report order. `miss`
/// is a request whose path no route takes but its host's `/` fallback.
const KINDS: [&str; 8] = [
    "exact", "prefix", "regex", "method", "header", "query", "fallback", "miss",
];

/// A request in owned form; [`Request::view`] borrows it for a lookup.
#[derive(Clone)]
struct Request {
    /// Index into [`KINDS`].
    kind: usize,
    host: String,
    /// The virtual host pattern the request's host picks.
    vhost: String,
    method: Method,
    path: String,
    query: Option<String>,
    headers: HeaderMap,
}

impl Request {
    fn view(&self) -> RequestView<'_> {
        RequestView::new(
            &self.method,
            self.path.as_bytes(),
            self.query.as_deref().map(str::as_bytes),
            &self.headers,
        )
    }
}

fn prefix(p: &str) -> Option<PathMatcher> {
    Some(PathMatcher::new(PathKind::Prefix, p, false).expect("prefix"))
}

/// `n` routes in the shapes an edge carries. Hosts: `n / 50` exact names
/// (at least two), `n / 1000` `*.suffix` wildcards (at least one) and `*`;
/// eight routes in ten go to an exact host, one to a wildcard and one to
/// `*`. Exactly a tenth of the routes have a regex path, spread evenly;
/// the rest take turns among two exact paths, four prefixes, and a prefix
/// that also needs a method, a header or a query parameter. Every virtual host ends with a `/` fallback, and
/// those count towards `n`.
fn mixed_routes(n: usize, rng: &mut Rng) -> Vec<Generated> {
    let exact_hosts = (n / 50).max(2);
    let wildcards = (n / 1000).max(1);
    let fallbacks = exact_hosts + wildcards + 1;
    let regexes = n / 10;
    let others = n - fallbacks;
    let mut out = Vec::with_capacity(n);
    for i in 0..others {
        let (host, req_host) = match rng.below(10) {
            0..=7 => {
                let h = format!("svc{}.example.com", rng.below(exact_hosts));
                (h.clone(), h)
            }
            8 => {
                let w = rng.below(wildcards);
                (
                    format!("*.tenant{w}.example.net"),
                    format!("eu{}.cdn.tenant{w}.example.net", rng.below(100)),
                )
            }
            _ => (
                "*".to_owned(),
                format!("other{}.example.org", rng.below(100)),
            ),
        };
        let mut request = Request {
            kind: 0,
            host: req_host,
            vhost: host.clone(),
            method: Method::GET,
            path: String::new(),
            query: None,
            headers: HeaderMap::new(),
        };
        let mut matcher = RequestMatch::default();
        // Exactly `regexes` regex routes, spread evenly through the table.
        let kind = if (i + 1) * regexes / others != i * regexes / others {
            0
        } else {
            1 + i % 9
        };
        match kind {
            0 => {
                let (pattern, path) = match i % 3 {
                    0 => (
                        format!("/r{i}/v[0-9]+/items/[0-9]+"),
                        format!("/r{i}/v2/items/{}", rng.below(100_000)),
                    ),
                    1 => (
                        format!("/r{i}/users/[a-z0-9-]{{1,32}}/orders"),
                        format!("/r{i}/users/user-{}/orders", rng.below(10_000)),
                    ),
                    _ => (
                        format!(r"/r{i}/assets/.+\.css"),
                        format!("/r{i}/assets/app/{}/main.css", rng.below(100)),
                    ),
                };
                matcher.path = Some(PathMatcher::new(PathKind::Regex, &pattern, false).unwrap());
                request.kind = 2;
                request.path = path;
            }
            1 | 2 => {
                let p = format!("/e{i}/health");
                matcher.path = Some(PathMatcher::new(PathKind::Exact, &p, false).unwrap());
                request.kind = 0;
                request.path = p;
            }
            3..=6 => {
                matcher.path = prefix(&format!("/api/p{i}/"));
                request.kind = 1;
                request.path = format!("/api/p{i}/objects/{}", rng.below(1_000_000));
            }
            7 => {
                matcher.path = prefix(&format!("/m{i}/"));
                matcher.method = Some(MethodMatcher::new(["POST", "PUT"]).unwrap());
                request.method = Method::POST;
                request.kind = 3;
                request.path = format!("/m{i}/submit");
            }
            8 => {
                matcher.path = prefix(&format!("/h{i}/"));
                matcher.headers.push(
                    HeaderMatcher::new("x-canary", ValueTest::Value(StringMatcher::exact("1")))
                        .unwrap(),
                );
                request
                    .headers
                    .insert("x-canary", HeaderValue::from_static("1"));
                request.kind = 4;
                request.path = format!("/h{i}/page");
            }
            _ => {
                matcher.path = prefix(&format!("/q{i}/"));
                matcher.query.push(QueryMatcher::new(
                    "version",
                    ValueTest::Value(StringMatcher::exact("2")),
                ));
                request.kind = 5;
                request.path = format!("/q{i}/search");
                request.query = Some(format!("q=term{}&version=2&page=3", rng.below(1000)));
            }
        }
        // Ordinary headers on every request, as a browser sends them.
        request
            .headers
            .insert("accept", HeaderValue::from_static("*/*"));
        request
            .headers
            .insert("user-agent", HeaderValue::from_static("bench/1.0"));
        out.push(Generated {
            host,
            matcher,
            request,
        });
    }
    let mut fallback_hosts: Vec<(String, String)> = (0..exact_hosts)
        .map(|h| {
            let name = format!("svc{h}.example.com");
            (name.clone(), name)
        })
        .collect();
    fallback_hosts.extend((0..wildcards).map(|w| {
        (
            format!("*.tenant{w}.example.net"),
            format!("www.tenant{w}.example.net"),
        )
    }));
    fallback_hosts.push(("*".to_owned(), "unknown.example.org".to_owned()));
    for (host, req_host) in fallback_hosts {
        let request = Request {
            kind: 6,
            host: req_host,
            vhost: host.clone(),
            method: Method::GET,
            path: "/index.html".to_owned(),
            query: None,
            headers: HeaderMap::new(),
        };
        out.push(Generated {
            host,
            matcher: RequestMatch {
                path: prefix("/"),
                ..RequestMatch::default()
            },
            request,
        });
    }
    assert_eq!(out.len(), n);
    let regex_routes = out
        .iter()
        .filter(|g| g.matcher.path.as_ref().map(PathMatcher::kind) == Some(PathKind::Regex))
        .count();
    assert_eq!(regex_routes * 10, n, "a tenth of the routes are regexes");
    out
}

/// A table of `n` routes and a stream of [`STREAM`] requests drawn from
/// them, [`MISS_PERCENT`] of them to paths no route but the fallback takes.
fn setup(n: usize) -> (RouteTree<usize>, Vec<Request>) {
    let mut rng = Rng(0x5eed_0000 + n as u64);
    let routes = mixed_routes(n, &mut rng);
    let mut stream = Vec::with_capacity(STREAM);
    for k in 0..STREAM {
        let mut r = routes[rng.below(routes.len())].request.clone();
        if rng.below(100) < MISS_PERCENT as usize {
            r.path = format!("/nothing/here/{k}");
            r.query = None;
            r.kind = 7;
        }
        stream.push(r);
    }
    // The answer a linear first-match gives, for every request.
    let want: Vec<Option<usize>> = stream
        .iter()
        .map(|r| {
            let view = r.view();
            routes
                .iter()
                .position(|g| g.host == r.vhost && g.matcher.matches(&view))
        })
        .collect();
    let tree = RouteTree::new(
        routes
            .into_iter()
            .enumerate()
            .map(|(at, g)| (g.host, g.matcher, at)),
    );
    for (r, want) in stream.iter().zip(&want) {
        let got = tree.route(&r.host, &r.view()).copied();
        assert_eq!(got, *want, "{} {}", r.host, r.path);
        assert!(got.is_some(), "every host has a fallback");
    }
    (tree, stream)
}

fn lookup(c: &mut Criterion) {
    let mut group = c.benchmark_group("routing");
    for n in SIZES {
        let (tree, stream) = setup(n);
        let mut k = 0;
        group.bench_function(n.to_string(), |b| {
            b.iter(|| {
                let r = &stream[k];
                k = (k + 1) & (STREAM - 1);
                tree.route(black_box(&r.host), &black_box(r).view())
                    .copied()
            })
        });
    }
    group.finish();
}

criterion_group!(benches, lookup);

/// Percentiles of `samples`, in nanoseconds, sorted in place.
fn percentiles(samples: &mut [u64]) -> [(f64, u64); 4] {
    samples.sort_unstable();
    let at = |q: f64| samples[((samples.len() as f64 * q) as usize).min(samples.len() - 1)];
    [
        (50.0, at(0.50)),
        (99.0, at(0.99)),
        (99.9, at(0.999)),
        (100.0, samples[samples.len() - 1]),
    ]
}

fn nanos(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

/// Times each lookup on its own and prints the percentiles.
fn latency() {
    let out = std::env::var_os("ROUTING_LATENCY_OUT").map(std::path::PathBuf::from);
    if let Some(dir) = &out {
        std::fs::create_dir_all(dir).expect("create ROUTING_LATENCY_OUT");
    }
    // The cost of the timer itself.
    let mut empty = vec![0u64; TIMED];
    for s in &mut empty {
        let t = Instant::now();
        black_box(());
        *s = nanos(t.elapsed());
    }
    let timer = percentiles(&mut empty);
    println!(
        "routing latency: timer alone p50 {} ns, p99 {} ns",
        timer[0].1, timer[1].1
    );
    for n in SIZES {
        let (tree, stream) = setup(n);
        // Warm the caches with one pass of the stream.
        for r in &stream {
            black_box(tree.route(&r.host, &r.view()));
        }
        let mut samples = vec![0u64; TIMED];
        for (i, s) in samples.iter_mut().enumerate() {
            let r = &stream[i & (STREAM - 1)];
            let t = Instant::now();
            black_box(tree.route(black_box(&r.host), &black_box(r).view()));
            *s = nanos(t.elapsed());
        }
        // The same samples by the kind of route each request was drawn for.
        let mut by_kind: Vec<Vec<u64>> = vec![Vec::new(); KINDS.len()];
        for (i, &s) in samples.iter().enumerate() {
            by_kind[stream[i & (STREAM - 1)].kind].push(s);
        }
        let p = percentiles(&mut samples);
        println!(
            "routing latency: {n:>6} routes: p50 {} ns, p99 {} ns, p99.9 {} ns, max {} ns ({TIMED} lookups)",
            p[0].1, p[1].1, p[2].1, p[3].1
        );
        let mut kinds_json = Vec::new();
        for (name, mut v) in KINDS.iter().zip(by_kind) {
            if v.is_empty() {
                continue;
            }
            let k = percentiles(&mut v);
            println!(
                "routing latency: {n:>6} routes: {name:>8}: p50 {} ns, p99 {} ns ({} lookups)",
                k[0].1,
                k[1].1,
                v.len()
            );
            kinds_json.push(format!(
                "    \"{name}\": {{ \"lookups\": {}, \"p50_ns\": {}, \"p99_ns\": {} }}",
                v.len(),
                k[0].1,
                k[1].1
            ));
        }
        if let Some(dir) = &out {
            let json = format!(
                "{{\n  \"routes\": {n},\n  \"regex_share\": 0.1,\n  \"lookups\": {TIMED},\n  \
                 \"timer_p50_ns\": {},\n  \"timer_p99_ns\": {},\n  \"p50_ns\": {},\n  \
                 \"p99_ns\": {},\n  \"p999_ns\": {},\n  \"max_ns\": {},\n  \
                 \"by_kind\": {{\n{}\n  }}\n}}\n",
                timer[0].1,
                timer[1].1,
                p[0].1,
                p[1].1,
                p[2].1,
                p[3].1,
                kinds_json.join(",\n")
            );
            std::fs::write(dir.join(format!("routing-{n}.json")), json)
                .expect("write latency result");
        }
    }
}

fn main() {
    benches();
    Criterion::default().configure_from_args().final_summary();
    // `cargo test --benches` and `--list` run the binary only to check it.
    let checking = std::env::args().any(|a| a == "--test" || a == "--list");
    if !checking {
        latency();
    }
}
