# Route lookup at 100, 1,000 and 10,000 routes

Proxy week 8 (#98): how long `RouteTree` takes to pick a route as the table grows, with a tenth of the routes on regex paths. Measured with `crates/edgefront-proxy/benches/routing.rs` on a 4-vCPU cloud VM (Intel Xeon @ 2.30 GHz, 8 MiB L2 per core, Linux 6.18, rustc 1.97.0, release build, load average about 1.0) on 1 December 2026. Each of three runs timed the parent commit (1d8404e, the layout first published here on 30 November) and then this change, one after the other, so both sides saw the same host. Raw latency results are in [data/routing](data/routing): `run1` to `run3` for this change and `parent/run1` to `parent/run3` for the parent.

```sh
ROUTING_LATENCY_OUT=$PWD/docs/benchmarks/data/routing/run1 cargo bench -p edgefront-proxy --bench routing
```

## What runs

The table is generated from a fixed seed, so every run builds the same one. For `n` routes there are `n / 50` exact hosts (at least two), `n / 1000` `*.suffix` wildcards (at least one) and `*`. Eight routes in ten belong to an exact host, one to a wildcard and one to `*`. Exactly `n / 10` routes have a regex path, spread evenly through the table, in three shapes that each start with a literal segment: `/rN/v[0-9]+/items/[0-9]+`, `/rN/users/[a-z0-9-]{1,32}/orders` and `/rN/assets/.+\.css`. The rest take turns among exact paths (`/eN/health`), prefixes (`/api/pN/`), and a prefix that also needs a method (POST or PUT), a header (`x-canary: 1`) or a query parameter (`version=2`). Every virtual host ends with a `/` fallback, counted in `n`.

The requests are a stream of 4,096 drawn uniformly from the routes, each built to match its route, and 5% sent to a path that only the fallback takes (`miss`). Each carries `accept` and `user-agent` headers. Before anything is timed, every request is routed by the tree and by a linear first-match over its virtual host's routes in config order, and the two must agree.

- **criterion** (`routing/<n>`): the mean time of one lookup, host normalisation included, cycling through the stream.
- **latency**: 1,000,000 lookups from the same stream, each timed on its own with `Instant` after one warm-up pass. The timer alone costs 21 to 22 ns at p50 and 24 to 40 ns at p99 here; it is not subtracted, so the percentiles are an upper bound.

A uniform draw over every route is the hard case for caches: at 10,000 routes nearly every lookup reaches a route, matcher and regex that no recent lookup touched. Traffic on a real edge is skewed towards a few hot routes, which stay in cache.

## What changed

The first measurement (1.39 to 1.45 µs p99 at 10,000 routes on the earlier VM, 1.26 to 1.38 µs on this one) was over the week's 1 µs target. Almost all of a lookup at that size is waiting on memory that no recent lookup touched, so the change cuts the memory a lookup reads:

- **Regex routes run on a small DFA** (`crates/edgefront-proxy/src/route/dfa.rs`). The regex crate keeps a program, a pool of per-thread caches and a lazily built DFA for every pattern, each its own allocation, so a cold regex cost about 1 µs before reading the path. A pattern in the common subset (literals, `.`, bracket classes, `\d \w \s`, groups, alternation, counted and open repetition, a leading `^` and a trailing `$`) is now also compiled, when the config loads, into one allocation: the literal text every match starts with, a 128-byte class map and a one-byte-per-entry transition table. An ASCII value is checked against the shortest and longest possible match and that literal prefix, then walked from the state after the prefix. The benchmark's three shapes take 309, 648 and 337 bytes (16, 51 and 18 states). A value with a byte over 0x7F, or a pattern outside the subset or over 254 states, still goes to the regex crate. On ASCII values the subset reads the same in Unicode and ASCII mode, and a proptest and an exhaustive test over every pair of pattern pieces compare it with the regex crate.
- **The trie is flat.** All virtual hosts share four arrays: 32-byte nodes in breadth-first order (labels of up to 8 bytes inline, children adjacent), their first label bytes, long labels, and candidate lists, with a list of one kept in the node. Exact paths are nodes of the same trie, so a lookup is one walk with no extra hash lookup.
- **Candidates know what their filing proves.** A case-sensitive exact or prefix path is proven by where the route is filed. A route with nothing else matches without its conditions being read at all, and one with a method, header or query test skips the path comparison.
- **Host names hash with a multiply-and-rotate hash** instead of SipHash. The maps are built from config and only read per request, so flooding cannot grow a probe chain.

## Results

Mean per lookup (criterion, the middle estimate of each run):

| Routes | parent, runs 1 to 3 | this change, runs 1 to 3 |
|---:|---:|---:|
| 100 | 120, 124, 119 ns | 92, 93, 92 ns |
| 1,000 | 180, 197, 187 ns | 120, 126, 127 ns |
| 10,000 | 535, 533, 405 ns | 237, 212, 261 ns |

Each lookup timed on its own:

| Routes | run | parent p50 | parent p99 | parent p99.9 | p50 | p99 | p99.9 |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 100 | 1 | 140 ns | 323 ns | 568 ns | 103 ns | 232 ns | 397 ns |
| 100 | 2 | 139 ns | 292 ns | 604 ns | 101 ns | 218 ns | 319 ns |
| 100 | 3 | 138 ns | 286 ns | 427 ns | 130 ns | 310 ns | 711 ns |
| 1,000 | 1 | 181 ns | 680 ns | 1,002 ns | 130 ns | 359 ns | 681 ns |
| 1,000 | 2 | 181 ns | 712 ns | 1,031 ns | 129 ns | 275 ns | 455 ns |
| 1,000 | 3 | 183 ns | 724 ns | 1,041 ns | 129 ns | 321 ns | 492 ns |
| 10,000 | 1 | 383 ns | 1,314 ns | 1,591 ns | 208 ns | **616 ns** | 857 ns |
| 10,000 | 2 | 367 ns | 1,256 ns | 1,510 ns | 178 ns | **450 ns** | 672 ns |
| 10,000 | 3 | 385 ns | 1,384 ns | 2,786 ns | 210 ns | **632 ns** | 845 ns |

At 10,000 routes, by the kind of route each request was drawn for (run 1; run 3 is within 5% of it):

| Kind | Share | parent p50 | parent p99 | p50 | p99 |
|---|---:|---:|---:|---:|---:|
| exact path | 18% | 254 ns | 436 ns | 187 ns | 389 ns |
| prefix | 36% | 390 ns | 660 ns | 174 ns | 345 ns |
| regex | 10% | 1,102 ns | 1,502 ns | 472 ns | 705 ns |
| prefix and method | 10% | 367 ns | 638 ns | 228 ns | 430 ns |
| prefix and header | 10% | 446 ns | 744 ns | 431 ns | 657 ns |
| prefix and query | 9.5% | 471 ns | 831 ns | 410 ns | 670 ns |
| `/` fallback | 2% | 135 ns | 358 ns | 109 ns | 267 ns |
| miss (fallback) | 4% | 141 ns | 341 ns | 114 ns | 263 ns |

## Reading it

- **The 1 µs target is met.** At 10,000 routes the p99 is 450 to 632 ns, against 1,256 to 1,384 ns for the parent on the same host, and even the p99.9 (672 to 857 ns) is under 1 µs. No kind of route has a p99 over 0.71 µs.
- **Regex lookups** fell from 1.10 to 0.47 µs at p50. Most of what is left is reaching the route's conditions and its DFA, two or three cold cache lines each, rather than running it.
- **Plain prefixes** more than halved (390 to 174 ns at p50): the walk reads a few adjacent nodes, and the route itself is never read.
- **Header and query routes** gained least, since their test still reads the route's matcher and looks the header up in the request's map or parses the query string. They are now the slowest kinds, at 0.66 to 0.67 µs p99.
- **Growth.** A hundred times the routes now costs about 2.4 times the mean (92 to 212 to 261 ns), against 3.4 to 4.5 times for the parent. A virtual host still holds about 50 routes at every size. What grows is how much memory a uniform stream sweeps through.
- **Outliers.** The maximums (up to 2.9 ms) are the VM descheduling the benchmark thread, which a single-lookup timer catches whatever the table size.
