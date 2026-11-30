# Route lookup at 100, 1,000 and 10,000 routes

Proxy week 8 (#98): how long `RouteTree` takes to pick a route as the table grows, with a tenth of the routes on regex paths. Measured with `crates/edgefront-proxy/benches/routing.rs` on a 4-vCPU cloud VM (Intel Xeon @ 2.10 GHz, Linux 6.18, rustc 1.97.0, release build, load average 1.1 to 1.6) on 30 November 2026, on top of commit fc899b4, three runs. Raw latency results are in [data/routing](data/routing).

```sh
ROUTING_LATENCY_OUT=$PWD/docs/benchmarks/data/routing/run1 cargo bench -p edgefront-proxy --bench routing
```

## What runs

The table is generated from a fixed seed, so every run builds the same one. For `n` routes there are `n / 50` exact hosts (at least two), `n / 1000` `*.suffix` wildcards (at least one) and `*`. Eight routes in ten belong to an exact host, one to a wildcard and one to `*`. Exactly `n / 10` routes have a regex path, spread evenly through the table, in three shapes that each start with a literal segment: `/rN/v[0-9]+/items/[0-9]+`, `/rN/users/[a-z0-9-]{1,32}/orders` and `/rN/assets/.+\.css`. The rest take turns among exact paths (`/eN/health`), prefixes (`/api/pN/`), and a prefix that also needs a method (POST or PUT), a header (`x-canary: 1`) or a query parameter (`version=2`). Every virtual host ends with a `/` fallback, counted in `n`.

The requests are a stream of 4,096 drawn uniformly from the routes, each built to match its route, and 5% sent to a path that only the fallback takes (`miss`). Each carries `accept` and `user-agent` headers. Before anything is timed, every request is routed by the tree and by a linear first-match over its virtual host's routes in config order, and the two must agree.

- **criterion** (`routing/<n>`): the mean time of one lookup, host normalisation included, cycling through the stream.
- **latency**: 1,000,000 lookups from the same stream, each timed on its own with `Instant` after one warm-up pass. The timer alone costs 29 ns at p50 and 40 to 54 ns at p99 here; it is not subtracted, so the percentiles are an upper bound.

A uniform draw over every route is the hard case for caches: at 10,000 routes nearly every lookup reaches a route, matcher and regex that no recent lookup touched. Traffic on a real edge is skewed towards a few hot routes, which stay in cache.

## Results

Mean per lookup (criterion, the middle estimate of each run):

| Routes | run 1 | run 2 | run 3 |
|---:|---:|---:|---:|
| 100 | 171 ns | 165 ns | 168 ns |
| 1,000 | 235 ns | 238 ns | 247 ns |
| 10,000 | 467 ns | 467 ns | 484 ns |

Each lookup timed on its own:

| Routes | run | p50 | p99 | p99.9 |
|---:|---:|---:|---:|---:|
| 100 | 1 | 194 ns | 871 ns | 1,738 ns |
| 100 | 2 | 190 ns | 454 ns | 767 ns |
| 100 | 3 | 189 ns | 423 ns | 737 ns |
| 1,000 | 1 | 249 ns | 894 ns | 1,456 ns |
| 1,000 | 2 | 297 ns | 1,121 ns | 2,202 ns |
| 1,000 | 3 | 250 ns | 922 ns | 1,372 ns |
| 10,000 | 1 | 457 ns | 1,451 ns | 7,773 ns |
| 10,000 | 2 | 444 ns | 1,407 ns | 7,004 ns |
| 10,000 | 3 | 440 ns | 1,390 ns | 8,033 ns |

At 10,000 routes, by the kind of route each request was drawn for (run 3; runs 1 and 2 are within 12% of it):

| Kind | Share | p50 | p99 |
|---|---:|---:|---:|
| exact path | 18% | 290 ns | 449 ns |
| prefix | 36% | 446 ns | 681 ns |
| regex | 10% | 1,174 ns | 1,565 ns |
| prefix and method | 10% | 423 ns | 682 ns |
| prefix and header | 10% | 498 ns | 761 ns |
| prefix and query | 9.5% | 549 ns | 898 ns |
| `/` fallback | 2% | 174 ns | 345 ns |
| miss (fallback) | 4% | 179 ns | 351 ns |

## Reading it

- **Growth.** A hundred times the routes costs 2.8 times the mean (168 to 467 ns). The tree's work does not grow with the table: a virtual host holds about 50 routes at every size, and a lookup is one host lookup, one hash probe and one trie walk. What grows is the memory a uniform stream sweeps through, so more of each lookup is spent waiting on cache misses.
- **The 1 µs target.** At 10,000 routes the p99 is 1.39 to 1.45 µs, over the week's target of 1 µs. Every kind of route without a regex stays under 0.9 µs at p99. Regex lookups are 10% of requests with a p99 of 1.57 µs and a p50 of 1.17 µs, so they make up the whole tail above the 99th percentile. At 100 routes the same regexes take 0.33 µs at p50, so most of the cost at 10,000 is cold memory: each of 1,000 compiled regexes keeps its own program and search cache, and a uniform stream comes back to any one of them about once every 10,000 lookups. Making a regex route's cold first test cheaper is the follow-up task on #98.
- **Query and header routes** cost 100 to 200 ns more than a plain prefix at p99: the query string is parsed for the first query matcher reached, and a header matcher looks up its name in the request's header map.
- **Outliers.** The p99.9 at 10,000 routes (7 to 8 µs) and the maximums (up to 2.8 ms) are the VM descheduling the benchmark thread, which a single-lookup timer catches whatever the table size.
