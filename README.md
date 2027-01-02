# edgefront

A self-hosted application edge in one Rust binary. It brings three projects together and is being built into a single Cargo workspace:

| Part | Started as | Today |
|---|---|---|
| Cache | cachet | An HTTP caching reverse proxy in Rust, split into `edgefront-cache` and the root package and served by the `edgefront` binary |
| Proxy | steer | A Go edge proxy and load balancer, ported to `edgefront-proxy` and `edgefront-core` and deleted from `legacy/` once the differential suite passed (see [Migrating from steer](#migrating-from-steer)) |
| Limiter | pacer | A C rate limiter and TCP proxy, ported to `edgefront-limiter` and `edgefront limits`; the C was deleted in week 4, after the port gave the same answers and the benchmark below (see [Migrating from pacer](#migrating-from-pacer)) |

All three keep their full history. The plan for the next year, three tracks in parallel, is in [ROADMAP.md](ROADMAP.md) and the issues labelled `roadmap`.

## Workspace

| Crate | What it holds |
|---|---|
| `crates/edgefront` | The `edgefront` binary: the cache node (cachet's command line, unchanged) and `edgefront proxy` |
| `crates/edgefront-core` | The listener, pooled HTTP/1.1 client, steer's config schema, metrics and admin plumbing |
| `crates/edgefront-proxy` | Routing, path cleaning, forwarding headers, request IDs and the HTTP/1.1 request path ported from steer |
| `crates/edgefront-cache` | cachet's caching policy, storage and purge |
| `crates/edgefront-limiter` | pacer's rate limiting algorithms |
| `crates/edgefront-difftest` | Differential tests against steer (built from history), pacer's recorded answers and cachet 0.1 |
| `.` (`cachet`) | The cache node's runtime still to move into the crates, and the reference `cachet` binary |

Which crate depends on which is in [docs/DESIGN.md](docs/DESIGN.md#crate-map).

Building needs a C compiler (zstd and libwebp are built from source) and, on x86-64, nasm for the AVIF encoder's assembly (`apt-get install nasm`, `brew install nasm`). `cargo build -p edgefront-cache --no-default-features --features compression` builds the cache without the image pipeline and needs neither libwebp nor nasm.

## Proxy (port of steer)

`edgefront proxy` runs the proxy from a steer configuration file, unchanged, in JSON or the same schema in TOML:

```sh
cargo build --release -p edgefront
target/release/edgefront proxy --check-config examples/steer/steer.json
target/release/edgefront proxy --config examples/steer/steer.json   # listens on 127.0.0.1:18080
```

The log is JSON on stdout (`EDGEFRONT_LOG` sets the filter, default `info`), one line per request with steer's fields, and SIGTERM drains in-flight requests before exiting. The request path behaves as steer's did: routing on host and longest prefix after path cleaning (and on the matchers below when a route has them), `X-Forwarded-*` rewritten and trusted only from `trusted_proxies`, request IDs accepted or generated and returned, hop-by-hop headers removed both ways, each cluster's `max_requests` and `timeout`, and steer's JSON errors (`no_route`, `overloaded`, `no_healthy_upstream`, `bad_gateway`, `upstream_timeout`, `bad_request`, `method_not_allowed`). `crates/edgefront/tests/e2e_port_http1.rs` holds the binary to a transcript recorded from steer, header values byte for byte, and in CI it also runs steer itself on the same 30 requests.

Each cluster balances as steer did: its `policy` is `round_robin` (smooth weighted, the default), `least_loaded` (power of two choices on in-flight requests times peak-EWMA latency) or `maglev` (consistent hashing on `hash_header`). Endpoints are grouped by `priority`; a level takes traffic in proportion to its share of available endpoints with an overprovisioning factor of 1.4, the rest spills to the next level, and below `panic_threshold_percent` (default 50) of total health every endpoint takes traffic. `crates/edgefront/tests/e2e_port_balancer.rs` sends 20,000 requests per policy over three priority levels with a manual clock and checks every pick against steer's balancer. [docs/DESIGN.md](docs/DESIGN.md#balancing) describes the balancers.

Health checks, outlier detection and retries run as steer's did, and steer's admin API listens on `admin_listen` (default `127.0.0.1:9901`) with steer's routes, JSON and token rules:

| route | auth | answer |
|---|---|---|
| `GET /healthz` | open | `{"status": "ok"}` |
| `GET /readyz` | open | `{"status": "ready"}`, or 503 `draining` after SIGTERM |
| `GET /clusters` | token | every cluster's balancer state and every endpoint's health, ejection and latency |
| `GET /metrics` | token | steer's Prometheus series, names and labels unchanged |
| `POST /reload` | token | re-reads the file; 400 `invalid_config` keeps the running configuration |

| variable | meaning |
|---|---|
| `EDGEFRONT_ADMIN_TOKEN` | bearer token for the admin API, at least 16 characters; required when `admin_listen` is not a loopback address |
| `EDGEFRONT_DRAIN_PERIOD` | how long `/readyz` reports draining before the listeners close (default `5s`, at most `10m`) |
| `EDGEFRONT_SHUTDOWN_TIMEOUT` | how long requests in flight then get to finish (default `30s`, at most `1h`) |

SIGHUP reloads like `POST /reload`. A reload keeps each endpoint's health, ejection and latency state by cluster name and address, and `listen` and `admin_listen` cannot change. SIGTERM or SIGINT drains: `/readyz` turns 503 and every response closes its connection for the drain period, then both listeners stop accepting. `crates/edgefront/tests/e2e_proxy_admin.rs` runs all of this against the binary.

### Routes, matchers and canaries

A route may ask for more than a host and a prefix, and may share its traffic between clusters. Steer's routes are unchanged, and the new fields serialize only when set:

```json
{"routes": [
  {"host": "api.example.com", "path_prefix": "/v1/",
   "headers": [{"name": "x-beta", "exact": "yes", "ignore_case": true}],
   "cluster": "api-next"},
  {"host": "api.example.com", "path_prefix": "/v1/",
   "weighted_clusters": {"clusters": [{"name": "api", "weight": 95}, {"name": "api-next", "weight": 5}],
                         "cohort": {"cookie": "session"}, "salt": "v1-rollout"}},
  {"path_prefix": "/checkout/", "cluster": "checkout",
   "mirror": {"cluster": "checkout-next", "sample_per_million": 100000, "timeout": "500ms"}},
  {"path_regex": "/admin/[a-z]+", "methods": ["POST", "DELETE"], "cluster": "admin"},
  {"path": "/healthz", "query": [{"name": "deep", "absent": true}], "cluster": "web"},
  {"path_prefix": "/reports/", "cluster": "api", "timeout": "60s",
   "retry": {"max_retries": 0},
   "request_headers": {"remove": ["x-debug"], "add": [{"name": "x-route", "value": "reports", "action": "overwrite"}]},
   "response_headers": {"add": [{"name": "cache-control", "value": "no-store", "action": "add_if_absent"}]},
   "host_rewrite": {"literal": "reports.internal"}},
  {"cluster": "web"}
]}
```

- **Path:** one of `path_prefix` (`/` when none is given), `path` (the whole path) or `path_regex` (the whole path matches; programs over 256 KiB are refused), with `ignore_case` for ASCII case. Paths are matched after cleaning, as steer's prefixes were.
- **`methods`**, compared case-sensitively.
- **`headers` and `query`:** up to 32 conditions each, every one with a `name` and exactly one of `exact`, `prefix`, `suffix`, `contains`, `regex`, `present: true`, `absent: true` or `range: {"start": a, "end": b}` (an integer in `a..b`), plus `ignore_case`, `invert` and `missing_as_empty`. Header names are case-insensitive, and a repeated header is matched on its values joined with `,`. Query names are compared after percent-decoding, and a repeated parameter is matched on its first value.
- **Order:** the most specific path is tried first: the longest literal start (a prefix, an exact path, or the literal text a regex begins with), and at equal length an exact path, then a prefix, then a regex. Routes that tie keep their order in the file. For steer's routes this is its longest-prefix rule, so a file routes the same however its routes are listed. Two routes with the same host and conditions are refused, because the second could never match.
- **`weighted_clusters`** takes the place of `cluster`. Each cluster owns a share of buckets in list order. A weight may be 0, up to 1,000,000, but the weights may not all be 0. With a `cohort` (`header`, `cookie` or `client_address`, the address the forwarding headers resolve), a client's bucket is a hash of that value with the `salt`, so the client stays on its cluster on every node. Raising the weight of the last cluster only moves clients into it, never out, so a canary listed last can go from 1% to 50% without bouncing anyone. Without a cohort, or when a request lacks the key, the bucket is drawn at random. `crates/edgefront-proxy/tests/routing.rs` serves such a split and checks its share and its cohorts through a reload.
- **`mirror`** sends a copy of the route's requests to a shadow `cluster` as well, as Envoy's request mirroring does. The copy goes to the endpoint the shadow cluster's balancer picks, with the forwarded headers, the whole body and `-shadow` after the host name (`app.example.com-shadow`; `shadow_host_suffix: false` turns that off). Its answer is read and thrown away. `sample_per_million` copies that share of requests (all of them by default). A body over `max_body_bytes` (64 KiB by default, at most 16 MiB) is not copied, or has its copy abandoned once it passes the cap. Each copy has its own `timeout` (1 s by default, at most 1 minute) and at most `max_in_flight` copies run at once (256 by default); a request that finds them all running is not copied. Copies to an HTTP/1.1 shadow go over connections of the mirror's own, at most `max_connections` to each endpoint (128 by default, at most 4,096). A request that finds them all busy is not copied, and nothing is connected for it. A copy that runs out of time keeps its connection until the late answer arrives (up to 5 s more), and the next copy reuses it. With `batch` (`{"max_batch": 8, "window": "1ms"}` when given empty; `max_batch` at most 256, `window` 1 to 100 ms and shorter than the `timeout`), copies with no body to an HTTP/1.1 endpoint are gathered and go together on one of those connections, pipelined in one write, once `max_batch` of them are waiting or `window` after the first. A batch's copies share its first copy's timeout, and a shadow that does not take pipelined requests answers the first copy of each batch while the rest count as lost. Copies to an HTTP/2 shadow share the cluster's connections, and a late copy has its stream reset. Nothing the shadow does reaches the client: the copy never waits for room, never holds the primary's body back, and its errors only count. Copies are not retried and take no place under the shadow cluster's `max_requests`, but its endpoints count them in flight. A reload that keeps a route and its mirror keeps the copies running and their counts. Cache hits and requests a cluster refuses for `max_requests` are not copied. `crates/edgefront-proxy/tests/mirroring.rs` sends copies over TCP to shadows that answer, stall, refuse connections or come from discovery.
- **Route policy** replaces what a route's cluster would do, as Envoy's route-level settings do. `timeout` replaces the cluster's for the whole exchange (`0s` lifts it, at most 1 hour), and its response edits reach the proxy's own `504` too. `retry` takes any of a cluster's retry fields (`max_retries`, `retry_on`, `per_try_timeout`, `backoff_base`, `backoff_max`, `max_body_bytes`) and keeps the cluster's value for the rest, or the defaults of an empty `retry` block when the cluster has none; `max_retries: 0` turns retries off for the route. The retry budget stays the cluster's, shared by all its routes; a cluster without retries gets one with the default settings when one of its routes turns them on. Validation lays the route over each cluster it sends to and refuses a per-try timeout longer than the timeout or a backoff cap below the base, naming the field. `request_headers` and `response_headers` each `remove` names and then `add` values with an `action` of `append` (the default), `overwrite`, `add_if_absent` or `overwrite_if_present`, at most 64 edits, never to a hop-by-hop header, `Host` or `Content-Length`. Request edits run after the forwarding headers, so a mirror's copy carries them too; response edits reach every answer the route gives, a cache hit included. `host_rewrite` sends `literal` as the `Host`, or the value of the request `header` it names when there is exactly one that is a host, or the address of the `endpoint` each attempt goes to; the client's host still travels in `X-Forwarded-Host`. `crates/edgefront-proxy/tests/route_policy.rs` checks each over TCP.

`crates/edgefront/tests/e2e_routing.rs` runs a rollout against the binary. A `/checkout/` route splits `stable` and `canary` on a `session` cookie and mirrors 10% of its requests to a shadow that takes a second to answer, against a 250 ms mirror timeout. 20,000 users send a request at each of five stages (1%, 5%, 10%, 25% and 50%), with `POST /reload` between them. At every stage the canary holds its weight within 1 percentage point of the users, no user leaves it, repeat requests land where the first did, and an `x-canary: force` route and a plain `/static/` route keep their own clusters. About 10% of the 110,000 split requests reach the shadow with the `-shadow` host, the cookie and any body, no client sees the shadow's 500, and the mirrored requests answer with the same p99 as the rest (4.4 and 4.1 ms in a debug build).

What a mirror costs the primary under load is measured in [docs/benchmarks/mirroring.md](docs/benchmarks/mirroring.md) (`scripts/bench-mirroring.sh`, release build, 5,000 requests a second, 20 interleaved rounds per scenario, a 95.9% interval for the median p99 change against the same round's baseline). The target of at most 2% on the primary's p99 is not met yet. With a shadow four times slower than the mirror's timeout, the change is +5.2% at 10% mirrored (−0.5% to +7.6%) and +2.4% at 100% (+1.0% to +6.4%). Before the mirror had its own connections it was +35% and +96%, because each timed-out copy closed its connection and the next opened another; now 128 kept connections carry about 128 copies a second to that shadow and refuse the rest. With a shadow that answers at once and takes every copy, the change is +6.1% at 10% (+2.2% to +10.7%) and +9.6% at 100% (+8.0% to +17.6%), at about 13.6 µs of proxy CPU a copy. p50 does not move. Since 13 December, copies to an HTTP/1.1 shadow run on a thread of their own (`edgefront-mirror`), not on the workers that serve the primaries. The host available that day was too noisy to show whether that helps: run interleaved with the build before it, the new build's p99 was +5.0% (−13.8% to +24.8%). Sampling the proxy's threads shows the copies' CPU, about 14 µs a request at 100% to a fast shadow, left the workers for that thread, and a copy the shadow has no connection for is now refused before it is built. A `perf` profile on 14 December put two thirds of a copy in the kernel's two calls; gathering copies so that thread wakes once for a few of them cut its CPU per copy by 22%. A `perf` profile with call graphs on 15 December cut the workers' share of a copy: the sampling draw now comes before anything is built, the shadow host is written in one allocation, and the mirror's thread stays awake while copies keep coming, so the workers no longer wake it. The workers' time under `tee` fell from 1.18 to 0.42 µs a request at 10% mirrored and from 3.56 to 2.65 µs at 100%. On 19 December the balancer's pick, which every request and every copy makes, stopped allocating for clusters of up to 32 endpoints and stopped reading the time for endpoints never ejected: it takes 102 ns over one endpoint and 719 ns over 100, against 126 ns and 1.16 µs, and the shadow's pick and lease on the workers fell from 1.25 to 0.88 µs a copy. A second change that day made the shadow's connection lease hash addresses with FNV-1a, 99 to 80 ns a lease on one thread. On 20 December the lease stopped taking a lock on the workers: 54 to 34 ns on one thread, and 1.33 µs to 572 ns with two threads leasing for one endpoint. A host that probed quiet enough re-measured both scenarios, but it got noisier during the runs (baseline p99 147 to 204 µs, then 142 to 350 µs). With a slow shadow the change was +4.0% at 10% mirrored (−3.8% to +11.4%) and +6.4% at 100% (−1.2% to +14.5%), so the 2% target is still not shown. An interleaved comparison of the builds with and without the mirror's thread could not tell them apart (+5.0%, −5.8% to +14.2%). Later that day a second host stayed quiet through 20 rounds of each set (baseline p99 125 to 165 µs) and resolved both questions. The cost is real: +2.8% at 10% to the slow shadow (+0.7% to +7.6%) and +12.5% at 100% to the fast one (+4.4% to +18.4%), at 14.3 µs of proxy CPU a copy. The mirror's thread makes it worse: paired by round, the build with the thread had a p99 +10.9% (+6.8% to +20.0%) against the same build with copies on the workers, so the thread is to go. On 21 December it went: copies run on the workers again, as tasks beside the primaries, with the lock-free lease and the refusal before a copy is built kept. On 22 December a copy started writing its request and parsing its answer in its own task (`edgefront_proxy::shadow`), without hyper's client connection and its second task, channel and wake-ups. Run in 20 interleaved rounds against the build before it, a copy to a fast shadow cost the proxy 15.9 µs a request against 24.1, −9.1 µs paired by round (−12.3 to −3.3). That host was too noisy for the p99 (baseline 180 to 389 µs), so the 2% target is still to be shown.

### Failover drill

`examples/failover.sh` is steer's failover drill run against `edgefront proxy`. Two primary upstreams and one backup sit behind the proxy, the load runs at 200 requests per second, and one fault lands in each 10-second phase while the load runs. The drill runs once with `examples/failover/resilient.json` (health checks, outlier detection, retries, priority failover) and once with `examples/failover/plain.json` (the same endpoints and timeouts, none of those features); both are steer's `examples/steer.json` and `steer-plain.json` unchanged. The upstreams and the load generator are `edgefront-difftest upstream` and `edgefront-difftest loadgen`, ports of steer's `cmd/upstream` and `cmd/loadgen` with the same flags and the same open-loop measurement, so the drill needs no Go. Both drills, measured one after the other on the same 4-vCPU Xeon at 2.1 GHz, with every process on one machine:

| Phase, resilience on | edgefront success | p50 | p99 | p99.9 | steer success | p50 | p99 | p99.9 |
|---|---|---|---|---|---|---|---|---|
| 1. baseline | 100.00% | 1.9 ms | 2.7 ms | 4.2 ms | 100.00% | 1.3 ms | 2.0 ms | 2.5 ms |
| 2. kill -9 primary-a | 100.00% | 2.0 ms | 2.7 ms | 5.2 ms | 100.00% | 1.4 ms | 2.1 ms | 4.2 ms |
| 3. primary-b fails 50% of requests | 100.00% | 1.8 ms | 9.0 ms | 12.1 ms | 100.00% | 1.4 ms | 2.0 ms | 8.1 ms |
| 4. primary-b blackholed | 100.00% | 2.0 ms | 258.3 ms | 263.8 ms | 100.00% | 1.3 ms | 256.7 ms | 262.3 ms |

| Phase, resilience off | edgefront success | p50 | p99 | p99.9 | steer success | p50 | p99 | p99.9 |
|---|---|---|---|---|---|---|---|---|
| 1. baseline | 100.00% | 2.0 ms | 2.7 ms | 6.8 ms | 100.00% | 1.3 ms | 2.1 ms | 2.8 ms |
| 2. kill -9 primary-a | 55.00% | 1.8 ms | 2.6 ms | 4.3 ms | 55.00% | 1.3 ms | 2.0 ms | 3.6 ms |
| 3. primary-b fails 50% of requests | 26.50% | 1.9 ms | 2.6 ms | 3.0 ms | 27.95% | 1.3 ms | 2.0 ms | 3.5 ms |
| 4. primary-b blackholed | 2.70% | 2.3 ms | 1004.1 ms | 1004.4 ms | 2.70% | 1.6 ms | 1002.5 ms | 1003.0 ms |

Each phase sends 2,000 requests. With the features on, edgefront keeps every request through every fault, as steer did in its published table, and ends in the same state: both primaries out by health check, primary-b ejected twice, the backup taking 100% of the load. Phase 4's tail is the 250 ms per-try timeout moving a request off the blackholed primary before health checks take it out. With them off, the faults reach the client in the same proportions. edgefront's median is about 0.6 ms above steer's at this rate. `crates/edgefront/tests/e2e_port_failover.rs` runs the same drill in process under `make test` and asserts the success rates, the tails and the end state, and CI's `failover-drill` job runs both scripts, each checked by `scripts/check-failover.sh`. `CHECK=1 examples/failover.sh` does the same locally.

### TLS

With a `tls` block the proxy listener terminates TLS on rustls. SIGHUP and `POST /reload` re-read every certificate and key: new handshakes get the new ones, and connections already open keep theirs. A reload cannot turn TLS on or off.

| setting | what it does |
|---|---|
| `certificates` | PEM chains and keys, chosen by exact or `*.` SNI from each certificate's DNS names (or `server_names`); the first is the fallback |
| `strict_sni` | refuse handshakes whose name no certificate covers, instead of serving the fallback |
| `min_version`, `cipher_policy`, `cipher_suites` | steer's version and TLS 1.2 suite policy; the four AES-CBC suites of `compatible` are not offered, because rustls does not implement them, and each is logged |
| `handshake_timeout`, `max_concurrent_handshakes` | steer's limits on handshakes |
| `ocsp_stapling`, `ocsp_responder` | staple OCSP responses fetched and refreshed in the background (on by default); `ocsp_responder` overrides the certificate's `http://` responder |
| `client_auth` | `ca_file` and `required` (default true): verify client certificates; their SANs and SPIFFE ID reach routing |
| `acme` | issue and renew a certificate over ACME (below) |

Session tickets resume across reloads, and their keys rotate hourly. Requests that arrive over TLS send `X-Forwarded-Proto: https` upstream. A cluster's `allowed_clients` (`spiffe://` IDs, `/*` prefixes and `dns:<name>`) admits only matching client certificates and answers others `403 client_not_allowed`. The verified SPIFFE ID goes upstream as `X-Client-Spiffe-Id`, and a client's own value is always removed. A cluster's `tls` block reaches its endpoints over TLS or mutual TLS:
- `ca_file` is the only trust;
- `server_name` sets the SNI and the name to verify;
- `cert_file` and `key_file` are the client certificate.

The failover drill keeps its 100.00% table over HTTPS with mutual TLS.

`tls.acme` gets the certificate from an ACME CA (RFC 8555) and renews it at two thirds of its lifetime:

```json
"tls": {
  "certificates": [],
  "acme": {
    "directory": "https://acme-v02.api.letsencrypt.org/directory",
    "contact": ["mailto:ops@example.com"],
    "domains": ["example.com", "www.example.com"],
    "challenge": "tls-alpn-01",
    "state_dir": "/var/lib/edgefront/acme"
  }
}
```

| setting | meaning |
|---|---|
| `challenge` | `http-01` (default; needs `http_listen`, such as `":80"`), `tls-alpn-01` (answered by the proxy listener itself, which must be the name's port 443), or `dns-01` (needs `dns_hook`, a command run as `<hook> set\|clear <name> <value>`; the only one for `*.` names) |
| `state_dir` | the account key, the account URL and the issued certificate and key, at mode 0600 |
| `ca_file` | the CAs the directory's certificate must chain to; by default the system bundle |

`/metrics` adds `edgefront_acme_certificate_expiry_seconds` and `edgefront_acme_renewals_total{result}`. A failed renewal is retried with backoff from 5 minutes to 6 hours. `crates/edgefront-core/tests/acme.rs` and `crates/edgefront/tests/e2e_acme_mtls.rs` issue against Pebble in Docker. The end-to-end test issues the proxy's certificate over TLS-ALPN-01, and then a client that trusts only Pebble's root and presents a certificate reaches a mutual-TLS upstream through it.

### HTTP/2 and gRPC

An `http2` block turns on HTTP/2 towards clients: a TLS listener offers `h2` before `http/1.1` over ALPN, and with `"cleartext": true` a plain listener also takes prior-knowledge HTTP/2 (h2c) on the same port as HTTP/1.1.

```json
"http2": {"max_concurrent_streams": 100, "initial_stream_window": 1048576,
          "initial_connection_window": 4194304, "max_frame_size": 16384,
          "max_header_list_size": 65536, "cleartext": false, "adaptive_window": false}
```

Those are the defaults; a reload cannot change the block. h2spec passes all 146 cases against the TLS listener.

A cluster's `protocol` chooses the version spoken to its endpoints: `http1` (the default), `http2` (prior knowledge in cleartext, `h2` over ALPN with TLS), or `auto` (HTTP/2 where the endpoint speaks it, HTTP/1.1 where it does not, decided before a request is sent and remembered for five minutes). HTTP/2 upstreams share a pool of at most three connections per endpoint, 100 streams each before another opens. Its windows start at 1 MiB a stream and grow with the measured bandwidth-delay product up to 16 MiB. A stream the endpoint refused unprocessed (GOAWAY or `REFUSED_STREAM`) may be retried whatever its method. Health checks speak HTTP/1.1.

gRPC (`content-type: application/grpc...`) needs `protocol` `http2` or `auto`. Messages, trailers and statuses pass through as sent, `grpc-timeout` bounds the call together with the cluster's `timeout`, and the endpoint is sent the time left. When the proxy answers a gRPC call itself, the answer is a gRPC status: no route is `UNIMPLEMENTED`, an unreachable or failing endpoint `UNAVAILABLE`, and a timeout `DEADLINE_EXCEEDED`.

On this Mac (16-core arm64), the release build added a 45 to 57 µs p50 to a loopback HTTP/2 call over three runs of `crates/edgefront/tests/e2e_h2_grpc.rs`. That test also runs all four gRPC call types through the binary, and a page with 60 assets over one TLS connection.

`crates/edgefront-bench/scenarios/h2_grpc.toml` benchmarks HTTP/2 GETs and unary gRPC calls through edgefront proxy, Envoy and HAProxy at 1,000 concurrent streams, HTTP/2 on both sides (`edgefront-bench run --scenario crates/edgefront-bench/scenarios/h2_grpc.toml --targets edgefront-proxy-h2,envoy-h2,haproxy-h2 --target-cpus 1`). The bench workflow's `h2-grpc` job runs it on every push to main and checks that every request was answered and about 1,000 streams were open at once. On a 4-core hosted runner, each proxy on one CPU, all three answered every request at a 201 ms p50 (the origin holds each 200 ms); edgefront peaked at 21.8 MiB RSS for GETs and 22.4 MiB for gRPC against Envoy's 33.2 and 35.7 MiB and HAProxy's 16.4 and 16.3 MiB, using 0.34 and 0.45 cores against Envoy's 0.45 and 0.52 and HAProxy's 0.20 and 0.24 ([docs/benchmarks/h2-grpc.md](docs/benchmarks/h2-grpc.md)).

### Service discovery

A cluster can take its endpoints from DNS, SRV records, a watched file, Kubernetes EndpointSlices or a delta feed instead of, or as well as, its `endpoints` list. The `discovery` block lists the sources in order; for an address several sources name, the first wins its weight, priority, zone and readiness.

```json
"discovery": {
  "sources": [
    {"dns": "api.internal:8080"},
    {"srv": "_http._tcp.api.internal"},
    {"file": "/etc/edgefront/api.json"},
    {"kubernetes": {"namespace": "prod", "service": "api", "port": "http"}},
    {"delta": {"url": "http://feed:9000/v1/clusters/api"}}
  ],
  "dns_servers": ["10.0.0.2:53"]
}
```

- **DNS** looks up a name's A and AAAA records on a fixed port, again when the shortest TTL runs out (at most every 500 ms). A record that goes stops taking traffic within one TTL plus one second.
- **SRV** records give each endpoint its port, and their priorities and weights map onto edgefront's: the lowest priority serves, the next waits as a backup, and weights split the load.
- **A file** is JSON, `{"endpoints": [{"address": "10.0.0.1:8080", "weight": 2, "priority": 0, "zone": "a", "ready": true}]}`, with only `address` required. Edits in place and atomic renames are both seen, 50 ms after the file holds still.
- **Kubernetes** lists and watches a Service's EndpointSlices, in a pod with its service account, or against `api_server` with `ca_file` and a token or client certificate. A failing readiness probe takes an endpoint out of the balancer without removing it. It needs only `list` and `watch` on EndpointSlices; CI's `kind` job runs it against a kind cluster's API server with such an account (`scripts/kind-discovery.sh`, `crates/edgefront-proxy/tests/discovery_kind.rs`).
- **A delta feed** streams endpoint changes over HTTP/2 (`edgefront_proxy::discovery::delta`): a snapshot, then one line per change, resumed from a token after a break, so large fleets change without full reloads. Over https it needs `ca_file`, and can send a `token_file`.

Only ready endpoints take traffic. With discovery, `endpoints` may be empty; when it is not, the listed endpoints are one more source after the discovered ones, and serve until the sources first answer. A cluster with no endpoint yet answers 503. A source that fails (a DNS timeout, a broken file, a feed that went away) keeps its last good endpoints serving, and shows in `/metrics`:

| family | labels | what |
|---|---|---|
| `edgefront_discovery_endpoints` | cluster | endpoints discovered, ready or not |
| `edgefront_discovery_updates_total` | cluster, source | successful answers |
| `edgefront_discovery_failures_total` | cluster, source | failed reads |
| `edgefront_discovery_stale` | cluster, source | 1 while a failed source's last good set is kept |
| `edgefront_discovery_refused_total` | cluster | sets refused (over 200,000 endpoints, or more than the balancer takes) |
| `edgefront_discovery_apply_duration_seconds` | cluster | from an update arriving to the cluster balancing on it |

A change patches only the cluster it touches, at the cost of the change rather than of the cluster: removed endpoints go out, added ones come in, and the balancer, health checks and metrics are updated by the same changes. Health checks and outlier detection follow the new endpoints without restarting, and a reload that keeps a cluster's sources keeps its discovery running. `crates/edgefront/tests/e2e_discovery.rs` drives live traffic through the binary from DNS, SRV, a file and a delta feed while endpoints come, go, turn not ready and their sources fail, and every request is answered 200. `cargo bench -p edgefront-proxy --bench discovery` measures a delta feed of 100,000 endpoints taking 1,000 changes a second: each change reaches the balancer with a p99 of 2.1 to 4.4 ms (docs/DESIGN.md, *Service discovery*).

### Migrating from steer

steer is fully ported, and `legacy/steer` is deleted. Its history stays reachable: `git log -- legacy/steer` lists every commit that touched it in this repository, and `git log c57a076^2` lists its own 23 commits from before the merge. `make steer-src` extracts it at its last commit. To move a steer deployment to `edgefront proxy`:

- **The configuration file is unchanged.** steer's JSON loads as it is, and TOML with the same schema works too. `edgefront proxy --check-config <file>` checks it, certificates included. steer's examples are in `examples/steer/`.
- **Rename the environment variables** from `STEER_` to `EDGEFRONT_`: `EDGEFRONT_ADMIN_TOKEN`, `EDGEFRONT_DRAIN_PERIOD`, `EDGEFRONT_SHUTDOWN_TIMEOUT`, and `EDGEFRONT_LOG` instead of `STEER_LOG_LEVEL`. The configuration path is `--config <file>` instead of `STEER_CONFIG`.
- **The admin API, `/metrics`, the request log and SIGHUP and SIGTERM handling are steer's**, and the metric names and labels are unchanged, so dashboards and alerts keep working.
- **TLS differs in two places, both because rustls lacks the feature.** The four AES-CBC suites of `cipher_policy: "compatible"` are not offered: they are dropped with a warning each, and a `cipher_suites` list of only CBC suites is refused. A client whose ALPN list lacks `http/1.1` gets `no_application_protocol` instead of a connection without ALPN.
- **What steer did not have:** OCSP stapling, session tickets that survive reloads, client certificates, TLS to upstreams, and ACME (see [TLS](#tls)).

[docs/benchmarks/steer-go-vs-rust.md](docs/benchmarks/steer-go-vs-rust.md) compares the two on the shared harness. At 10,000 connections edgefront's peak RSS is 220.9 MiB against steer's 337.5 MiB in cleartext, and 309.3 against 495.3 MiB over TLS. Both carry every request at the same rates and medians. edgefront uses 4 to 19% more CPU at 20,000 requests per second, and its binary is 7.8 MiB against steer's 7.3 MiB stripped. The bench workflow's `proxy-p99-gate` fails a change that raises edgefront proxy's p99 by more than 5% against its parent commit.

## Limiter (port of pacer)

`edgefront-limiter` holds libpacer's algorithms, ported to safe Rust, and pacerd's config. Built with `default-features = false` its only dependency is serde, for the config; the default `http` feature adds the [HTTP limits](#http-limits) layer for the proxy, on the proxy's own crates:

- `Gcra`: an exact token bucket (the generic cell rate algorithm) whose arrival time is one `AtomicU64` updated by compare-and-swap. `take`, `take_upto`, `take_range`, `refund`, `remaining` and `reconfigure` never lock, and a denied take says exactly how many nanoseconds to wait before it would be admitted. The arrival time counts from a moving epoch, so unlike pacer's it keeps working past 4.5 years of uptime: any `u64` of nanoseconds is a valid time.
- `clock`: the epoch arithmetic and the clocks that give `now_ns`: `MonotonicClock`, and `ManualClock` for tests and simulations.
- `Table`: a fixed-memory map from keys (an API key, an address) to their own bucket, in power-of-two shards, keyed by SipHash with a random key. When it is full it reclaims idle entries, then denies new keys or evicts the coldest of eight, and it never drops a key that holds a concurrency slot (`hold`/`release`). Each shard keeps its arrival times from its own moving epoch, so keyed limits also work past 4.5 years of uptime.
- `Window`: a sliding-window counter of up to 16 buckets, for quotas such as 1,000 requests an hour, that weights the oldest bucket by the part of it still inside the window.
- `rate::RateSpec`: rates as operators write them, with fractions and units up to days: `0.5/s`, `90/min`, `2.5/10s burst 5`, `10000/day`. Each is held as an exact fraction and enforced within 0.1% of it, or refused with the reason. Periods of an hour or more without a burst become window quotas (`rate::Quota`, at most N in any window); shorter ones are token buckets.
- `config::LimiterConfig`: pacerd's listeners and limits. `parse_pacerd` reads an existing pacerd.conf with pacerd's own messages and line numbers, and the same settings load through serde as a TOML section, with each value written as in pacerd (`per_ip_conn_rate = "10/s burst 20"`). The TOML section also takes `RateSpec` rates (`"0.5/s burst 30"`) and a per-client connection quota (`per_ip_conn_quota = "10000/day"`); see [the reference below](#limiter-config-reference).
- `conn::Admission`: pacerd's checks at accept, in its order: the listener's `max_conns`, then the client's `per_ip_max_conns` and `per_ip_conn_rate` in one table call, with IPv6 clients grouped by `ipv6_prefix`, then edgefront's `per_ip_conn_quota` on a `QuotaTable`, a fixed-memory table of per-client sliding windows sized and full-policied like the client table. A refusal takes nothing and is counted under its reason (pacerd's `listener_full`, `per_ip_conns`, `per_ip_rate`, `table_full`, and `per_ip_quota`); an admitted connection holds a `Permit` that gives everything back when dropped, and a reload changes the limits in place without touching open connections. A quota's new limit keeps each client's count; a new window starts every client afresh.
- `shape::Bandwidth` and `shape::Shaper`: pacerd's byte shaping, `per_ip_bandwidth` per client and `bandwidth` per listener. Before every read a connection reserves as many bytes as its buffer has room for, in reads of at least 4 KiB, and when either bucket is short it leaves the socket unread until the retry time, so TCP flow control holds the sender back and the proxy keeps one fixed buffer per direction. A connection that finds the listener's shared bucket short books its next 4 KiB there (`Gcra::book`, which takes tokens that are not there yet), so connections waiting for the link are served in the order they asked.
- `slowloris::SlowCheck`: pacerd's `min_rate` cut-off. Each connection counts the bytes it moves both ways in a window of the minimum's length; once a whole window has passed it is checked every tenth of a window, and one that moved fewer bytes than the minimum is closed as `slow_client`, unless our own shaping held it back during that window.
- `lint`: eleven lints for configs that parse but cannot work as written, such as a client table smaller than `max_conns` (new clients are refused while the listener has room), a listener that takes another's traffic, a per-client limit that can never bind, or an upstream that loops back. `edgefront check [--allow CLASS]... FILE` prints each as `FILE:LINE: warning[CLASS]: ...` for a pacerd.conf or a `.toml` limiter section, and exits 1 if there are any; the classes are listed in [docs/DESIGN.md](docs/DESIGN.md#config-lints).

Every call takes the time in nanoseconds from the caller, so the library reads no clock and its answers are exact:

```rust
use edgefront_limiter::{Rate, Table, TableConfig};

const SEC: u64 = 1_000_000_000;
// 100 requests a minute per API key, in bursts of up to 10.
let limits = Table::new(&TableConfig::new(100_000, Rate::new(100, 60 * SEC, 10)))?;
let d = limits.take(b"alice", now_ns, 1)?;
if !d.allowed {
    // d.retry_after_ns: 600,000,000 right after a full burst.
}
```

`edgefront-difftest` holds the port to libpacer. libpacer's C driver read one operation per line and printed each decision with the full state after it; `edgefront-difftest pacer-rust-driver` answers the same protocol from the Rust crate. Before the C was deleted, its answers were recorded: the four golden transcripts and one million generated operations (by digest), and pacerd's config reader's answers for its whole corpus and 2,000 mutants. `make difftest-pacer` (`edgefront-difftest pacer-recorded`) holds the Rust crate to all of them, and `crates/edgefront-difftest/tests/e2e_limiter_port.rs` runs them in CI on every push, plus a worked example of per-key limits, retry times and an hourly quota answered exactly. How the port was checked and where it deliberately differs from the C is in [docs/DESIGN.md](docs/DESIGN.md#porting-pacer-the-limiter-algorithms).

### L4 limits

`edgefront limits -c CONFIG` runs pacerd's TCP proxy from a pacerd.conf, unchanged, or from the TOML limiter section. Each listener relays to its upstream through one fixed buffer per direction and enforces the config at accept and on every read:

- **Connection limits.** `max_conns` per listener, `per_ip_max_conns` and `per_ip_conn_rate` per client (IPv6 clients grouped by `ipv6_prefix`), and the TOML-only `per_ip_conn_quota`. A refused connection is closed before any byte is read, and logged and counted under its reason.
- **Bandwidth.** `per_ip_bandwidth` and `bandwidth` shape both directions by leaving a socket unread until its bucket refills, so TCP flow control holds the sender back; connections waiting for a listener's shared bucket are served in the order they asked.
- **Slow clients.** `min_rate` closes a connection that moves fewer bytes than the minimum in a window, unless shaping held it back.
- **Failures.** Out of file descriptors, pending connections are accepted and closed at once and the process stays idle; with the client table full of active clients, new addresses are refused and tracked ones keep their limits; an upstream that refuses, times out, resets or goes silent closes the client with its reason.
- **Operation.** SIGTERM stops accepting and lets open connections finish until `drain_timeout`; SIGHUP applies new limits in place and refuses what needs a restart, keeping the running config. The log lines, counters and exit codes are pacerd's. The `admin_socket` speaks HTTP, and `edgefront ctl limits [-s SOCKET] stats|ping|reload|drain` is pacerctl.

```sh
edgefront limits -c pacerd.conf -t      # check the config
edgefront limits -c pacerd.conf         # run
edgefront ctl limits -s /run/pacerd/admin.sock stats
edgefront ctl limits -s /run/pacerd/admin.sock top 20          # busiest clients
edgefront ctl limits -s /run/pacerd/admin.sock client 192.0.2.7
```

`stats` prints pacerctl's counters, line for line. `top` and `client` are new: each client's open connections and what is left of its connection rate, byte rate and quota (`client=192.0.2.7 tracked=yes open=3 conn_tokens=8 byte_tokens=65512 quota_used=-`).

`examples/l4_limits.sh` is pacer's live demo on edgefront: the same config and clients, checking the connection-rate limit and its recovery, a slowloris client cut off beside a steady one, and a drain that finishes a download in flight byte for byte. CI runs it, and `crates/edgefront/tests/e2e_l4_limits.rs` runs it under `make test`. How it maps onto pacerd, and the two places it differs, are in [docs/DESIGN.md](docs/DESIGN.md#running-the-data-path-edgefront-limits).

### Address policy

A TOML limiter config can add an `[address_policy]` section to `edgefront limits`: allow and deny lists, classes of prefixes with limits of their own, IPv6 grouping per class, and the real client behind trusted proxies.

```toml
[address_policy]
header = "x-forwarded-for"                  # or "forwarded" (RFC 7239); leave out to limit the peer
trusted_proxies = ["10.0.0.1", "192.0.2.0/24"]
trusted_proxy_files = ["proxies.txt"]       # one prefix per line, # comments; paths beside the config
ipv6_prefix = 64                            # the default grouping

[[address_policy.classes]]
name = "blocked"
action = "deny"                             # allow, deny or limit
files = ["blocked.txt"]

[[address_policy.classes]]
name = "partners"
action = "limit"
prefixes = ["203.0.113.0/24", "2001:db8:100::/40"]
ipv6_prefix = 48                            # one /48 is one client
per_ip_max_conns = 50
per_ip_conn_rate = "100/s burst 200"
```

- **The most specific prefix wins**, whatever its class: a partner's /24 inside a denied /16 is the partner's. A prefix in two classes is refused when the config loads. An address no class lists gets the listener's own limits.
- **`deny` refuses with nothing read; `allow` lifts the per-client limits; `limit` replaces them** with the class's cap and rate, kept in a table of the class's own. The listener's `max_conns` and byte rates apply to everyone.
- **The client behind proxies**: with `header` set, the request head is peeked (the upstream still gets every byte), and `X-Forwarded-For` or `Forwarded` is walked from the right through the trusted proxies to the first address that is not one. What a client writes in the header itself is never reached; a connection from an untrusted peer is limited as that peer. An IPv4-mapped IPv6 address counts as its IPv4 address.
- **Operation.** `edgefront check edge.toml` and `edgefront limits -c edge.toml -t` report the lists' sizes and memory: a config with a million-prefix deny list prints `address_policy: 2 trusted proxies, 3 classes, 1000002 prefixes, 92517736 bytes`, then a line per class and per list file, in 1.0 s. SIGHUP re-reads the list files and swaps the new lists in without stopping lookups; a bad line refuses the reload and keeps the running policy. Refusals are logged as `conn rejected reason=class_deny class=blocked client=198.51.100.9`, and `edgefront ctl limits stats` adds a line with each verdict's count.

A list of a million prefixes loads and reloads in 0.3 to 0.4 s, and a lookup takes 34 to 35 ns at p99, measured on this Mac (details in [docs/DESIGN.md](docs/DESIGN.md#address-policy)). `crates/edgefront/tests/e2e_address_policy.rs` runs it behind two trusted proxies: deny from a list file, allow, a limited partner class, forged headers, a default client and a reload.

### HTTP limits

`edgefront proxy --config proxy.json --limits limits.toml` limits requests on the proxy's routes by any request field, counting every response or only the statuses you choose, with the standard RateLimit headers. The rules are the `[[http_limits]]` section of a TOML limiter config:

```toml
# Five failed logins per account a minute: only 401 and 403 count.
[[http_limits]]
name = "login"
rate = "5/min burst 5"                      # a RateSpec token bucket
key = ["header:x-user"]
count = [401, 403]                          # codes and classes ("4xx"); default every response
[http_limits.match]
path = "/login"
methods = ["POST"]

# Ten requests a second per API key under /api, held up to 500 ms instead of refused.
[[http_limits]]
name = "api"
routes = [0]                                # proxy routes by index; default all
rate = "10/s burst 10"
key = ["path_prefix:/api", "header:x-api-key"]
action = "delay"                            # block (default), delay or log
max_delay = "500ms"
[http_limits.response]                      # the refusal: 429 and a text body by default
status = 429
body = "{\"error\":\"rate limited\"}"
content_type = "application/json"
```

- **Keys** combine any of `path`, `path_prefix:/p`, `host`, `method`, `header:NAME`, `cookie:NAME` and `query:NAME`. A request missing one of the fields is not limited by that rule. The path is the cleaned one the proxy routed on, so `/./login`, `//login` and `/%6Cogin` are one key, and query values are percent-decoded. A header, cookie or parameter sent twice puts every such request in one shared bucket, so a client cannot pair a fresh value with the one the upstream reads. Keys are built on the stack and hashed past 31 bytes.
- **Counting on responses.** A rule with `count` takes its token when the request arrives, so concurrent guesses cannot slip through together, and gives it back once the response has a status the list excludes. A password guesser is refused after five failures without the upstream seeing a sixth; a user whose logins succeed is never limited.
- **Several rules on one request** are checked in order; one that refuses gives back what the earlier ones took.
- **Headers** (draft-ietf-httpapi-ratelimit-headers-11): `RateLimit-Policy: "login";q=5;w=60` and `RateLimit: "login";r=3;t=11;edgefront-ms=11873` on every response the rules applied to, and `Retry-After` on refusals. `t` is the whole seconds until the next token, rounded down as the draft's effective window must be; `edgefront-ms` is the same wait in milliseconds, rounded up, and `Retry-After` is the refusal's exact wait rounded up, so neither is early. `headers = false` leaves them out.
- **`edgefront check limits.toml`** builds the rules, naming the field of every mistake, and lints ones that cannot work: a key or path outside the match's `path_prefix` (`http-key-never-matches`), `header:host`, which HTTP/2 requests lack (`http-key-host-header`), a count of the rule's own refusal status (`http-count-own-status`), and `max_delay` without `delay`.
- The rules are fixed for the life of the process: a SIGHUP reload of a proxy with `--limits` is refused and logged, and the running configuration keeps serving.

`examples/http_limits.sh` runs both rules above against a small upstream and checks every step (CI runs it; `crates/edgefront/tests/e2e_http_limits.rs` runs it against the test build). Measured on this Mac ([docs/benchmarks/http-limits.md](docs/benchmarks/http-limits.md)): limiting adds 0.71 to 0.75 µs at p99 per request in the proxy pipeline, and at 50,000 requests per second over 100,000 paths the limited proxy admitted 900,475 requests where a replay of the schedule through the same rules admits 900,472, in the two runs whose requests arrived on time.

### Several limits, descriptors, costs and hot keys

Week 7 adds the pieces a real policy needs, all in edgefront-limiter:

- **All or nothing** (`multi::take_all`): a request checked against up to 16 limits, shared buckets or table keys, takes from every one or from none; a refusal refunds what the earlier limits took. Held by a proptest of 16 threads on five limits each.
- **Envoy descriptors** (`descriptor`): `DescriptorConfig::load` reads envoyproxy/ratelimit's YAML unchanged (domains, nested `key`/`value` descriptors, wildcard values, `unlimited`, `replaces`, `shadow_mode`, `share_threshold`, `detailed_metric`, `quota_mode`, `metadata`), with the service's own error messages, and `DescriptorLimiter::should_rate_limit` decides with its fixed windows. The decision service (`service::rls`) groups quota-mode descriptors by backend and model, refuses only when every group is spent, and returns the metadata of the descriptors still under their limit, so Envoy can route a request to a backend with quota left. Every `GetLimit` case of the service's `config_test.go` for its basic and wildcard configs gives the same answer. `service::rls_config` finds a deployment's files the way the service does, from its own environment variables or an `[rls]` section, and `edgefront check` loads a YAML file, a config directory or that section and lints it (`rls-zero-limit`, `rls-replaces-unknown`, `rls-shadow-no-limit`, `rls-wildcard-shadowed`).
- **Costs** (`cost`): an HTTP rule can charge `cost = "request_bytes"` (the `Content-Length`), `"graphql"` (a query's complexity, fields times their `first`/`last`/`limit`, from a GET's `query`), `"response_header:x-cost"` (booked after the response, so the key waits off the debt) or a fixed number, with `cost_missing` for requests that say nothing.
- **Hot keys** (`hotkey::HotTable`): sampled counts find the keys taking a large share of decisions and give each a sub-bucket per thread, rebalanced every millisecond, so one popular key no longer serialises every core: 115 to 279 million decisions a second on 16 threads against 17 to 22 million on one bucket ([docs/benchmarks/hot-key.md](docs/benchmarks/hot-key.md)).
- **NGINX bursts** (`burst::LimitReq`): `limit_req`'s `rate`, `burst`, `delay=N` and `nodelay` with NGINX's own millisecond arithmetic, so a request over the rate is held until its turn instead of refused.

`crates/edgefront-limiter/tests/e2e_descriptors.rs` runs nested descriptors with replaces and shared wildcards, five limits decided together, the three costs through the proxy's filter phases and a burst held 200 ms apart.

`edgefront rls` serves the decision service from an envoyproxy/ratelimit deployment's own files and environment variables (`RUNTIME_ROOT` and the rest, `GRPC_PORT`, default 8081), answering Envoy's `ShouldRateLimit` over gRPC with its counters in the process. `crates/edgefront-bench/scenarios/rls.toml` loads it and envoyproxy/ratelimit with Redis directly with those calls at 64 concurrent streams (`edgefront-bench run --scenario crates/edgefront-bench/scenarios/rls.toml --targets edgefront-rls,ratelimit-redis --target-cpus 2`; the bench workflow's `rls` job runs it on every push to main). On a 4-core Linux container, each service on two CPUs, edgefront answered 57,900 to 59,100 decisions a second at a 2.1 to 2.2 ms p99, against 13,600 to 13,700 at 12.5 to 12.7 ms for envoyproxy/ratelimit with Redis, with the load generator nearly saturating its own two CPUs ([docs/DESIGN.md](docs/DESIGN.md), "Serving it, and how fast it decides").

On the bench workflow's 4-core hosted runner, where the load generator has one CPU, two runs gave edgefront 66,984 and 42,600 decisions a second at a 1.58 and 2.66 ms p99, against 27,752 and 12,273 at 5.86 and 12.07 ms for envoyproxy/ratelimit with Redis: 2.4 and 3.5 times the decisions, short of the roadmap's 5 times at a p99 under 1 ms, with the generator the bottleneck in both places. edgefront's peak RSS there was 168 to 210 MiB against 36 to 56 MiB for the service and Redis. That was the counter table keeping a key per client per window; a counter is now keyed by the client alone and its next window takes over its last in place, which took a decision from 1.35 to 0.48 µs in `benches/decisions.rs` and the service's peak RSS in the same load from about 280 MiB to 29 MiB ([docs/DESIGN.md](docs/DESIGN.md), "Where a decision's time went"). A call whose body is one plain message is now answered without tonic's per-call decoder, encoder and buffers, in the bytes tonic would send, and bodies still on their way share one coarse clock instead of a timer each: 52,200 to 46,800 instructions a decision under callgrind, and 18.0 to 17.3 µs of CPU at 64 streams. The load generator's closed-loop streams now run on a single-threaded runtime per CPU, each owning its connections, and the `rls` job gives it the origin's idle CPU: on a 4-core container a second generator CPU now raises the decisions a second (107,000 to 117,000 on one, 118,000 to 126,000 on two, p99 1.02 to 1.09 ms) where it used to lower them, with the service using 1.8 of its two CPUs. On the bench workflow's runner, four `rls` runs on that code gave edgefront 78,443 to 121,141 decisions a second against 12,415 to 20,216 for envoyproxy/ratelimit with Redis, 5.8 to 6.4 times, at a peak RSS of 17.6 MiB; the p99 was 0.95 to 1.52 ms, under the roadmap's 1 ms in one run of the four, so that half of the goal is still open ([docs/DESIGN.md](docs/DESIGN.md), "Measured on the runner") The p99 was over 1 ms because of stalls of a few milliseconds while the host's own processes held one of the service's CPUs. tokio's LIFO slot kept a connection's calls on the worker the host had preempted, where the other worker could not take them. `edgefront rls` now runs without the slot (tokio's `tokio_unstable` cfg, set in .cargo/config.toml). On the runner that gave 207,312 to 213,555 decisions a second at a p99 of 0.52 to 0.54 ms and a p99.9 of 0.66 to 0.73 ms, against 147,641 to 150,202 at 0.77 to 0.80 ms (p99.9 0.90 to 2.76 ms) with the slot. That is 7.5 to 7.8 times envoyproxy/ratelimit with Redis, which answered 27,467 on the same runner ([docs/DESIGN.md](docs/DESIGN.md), "The runtime's LIFO slot").

Every decision front end shares one listener (`edgefront_limiter::service::DecisionServer`): HTTP/2 with prior knowledge beside HTTP/1.1, or h2 and HTTP/1.1 over TLS, with `GET /healthcheck` (503 once shutdown begins) and `GET /metrics` on the same port. A request's body is read whole first (1 MiB within 10 s), then at most `--max-in-flight` decisions run (1,024), `--max-queued` more wait (4,096) up to `--queue-timeout` (100 ms) or the call's `grpc-timeout`, and the rest are refused at once with `UNAVAILABLE` (503 for HTTP). TLS and client certificates come from envoyproxy/ratelimit's `GRPC_SERVER_USE_TLS`, `GRPC_SERVER_TLS_CERT`, `GRPC_SERVER_TLS_KEY`, `GRPC_CLIENT_TLS_CACERT` and `GRPC_CLIENT_TLS_SAN`. `/metrics` counts `edgefront_decision_requests_total` by front end and outcome (`ok`, `over_limit`, `invalid`, `error`, `refused`, `denied`), with a duration histogram, in-flight and queued gauges and connection and handshake counters.

`edgefront rls --redis ADDR` also serves the Redis front end there (`edgefront_limiter::service::resp_server`): RESP2 and RESP3 with redis-cell's `CL.THROTTLE` and the `INCR` and `EXPIRE` window commands, from keys held in the process (at most `--redis-max-memory` bytes, default 256 MiB, refused with Redis's `OOM` past that rather than evicted), with `REDIS_PASSWORD` for `AUTH`. `edgefront-bench resp` loads it and Redis with `redis-benchmark` pipelined (`crates/edgefront-bench/scenarios/resp.toml`): on two CPUs of a 4-core host, edgefront answered 1.33 million `CL.THROTTLE` and 1.60 million `INCR` a second against Redis 7.0's 0.89 million `INCR`, at the same CPU per command and about 20 MiB each. Against Redis 8.0 with redis-cell (v0.4.0, pinned by SHA-256), which the bench workflow runs on every change to the code, edgefront answered 4.6 times as many `CL.THROTTLE` a second (1.60 million against 0.35 million) with a seventh of the p99 (3.1 ms against 22.5 ms) ([docs/benchmarks/resp.md](docs/benchmarks/resp.md)).

`examples/redis_protocol.sh` swaps Redis for edgefront under a running app (Linux, redis-server and redis-cli, python3, curl). `examples/redis_protocol/app.py` limits through whatever answers at `REDIS_URL`: five requests per window per API key with `INCR` and `EXPIRE NX` in `MULTI`, and a login route with `CL.THROTTLE`. On Redis the windows limit and the login route fails closed, since Redis has no `CL.THROTTLE` without redis-cell. Then Redis stops and `edgefront rls --redis` takes its port with the same password. The app's process, file and `REDIS_URL` are unchanged: it reconnects and gets the same 200s and 429s, a window that ends on its `EXPIRE`, and a working login route. redis-cli reads its keys there, and `EVAL` gets a reason on a connection that stays open. CI runs it, and `crates/edgefront/tests/e2e_redis_protocol.rs` runs it under `make test`.

```sh
examples/redis_protocol.sh
# or the front end alone, for any Redis limiter client:
mkdir -p /tmp/rls/config && printf 'domain: app\ndescriptors: []\n' > /tmp/rls/config/app.yaml
RUNTIME_ROOT=/tmp/rls RUNTIME_SUBDIRECTORY= target/release/edgefront rls --listen 127.0.0.1:8081 --redis 127.0.0.1:6379
redis-cli CL.THROTTLE user:1 4 1 60
```

`examples/rls_envoy.sh` runs it under Envoy (Linux, Docker, python3, curl): `edgefront rls` on an envoyproxy/ratelimit config (`examples/rls_envoy/config/demo.yaml`, 3 requests a minute per API key, the partner's key `unlimited`, a `shadow_mode` limit on `/search`) and Envoy 1.39.6 with its global rate limit filter (`examples/rls_envoy/envoy.yaml`). Through Envoy a key gets three 200s and then 429s, the draft RateLimit headers come from the answer's quota with `duration_until_reset` ending the minute, the shadow limit refuses nothing, edgefront's `/metrics` and Envoy's `ratelimit.ok` and `over_limit` counters agree, and with edgefront stopped Envoy fails open (`failure_mode_deny: false`) until it is back. CI runs it, and `crates/edgefront/tests/e2e_rls_envoy.rs` runs it under `make test`.

```sh
examples/rls_envoy.sh
# or the service alone, on the same config:
RUNTIME_ROOT=examples/rls_envoy RUNTIME_SUBDIRECTORY= LIMIT_RESPONSE_HEADERS_ENABLED=true \
  target/release/edgefront rls --listen 127.0.0.1:8081
curl -s 127.0.0.1:8081/healthcheck; curl -s 127.0.0.1:8081/metrics | grep decision_requests
```

### Penalty box, bans and overload mode

- **Penalty box** (`penalty`): an HTTP rule with `[http_limits.penalty]` (`windows`, `window`, `timeout`, `max_timeout`, `forget`) boxes a key refused in that many windows running. A boxed key is refused before its limit's table is looked at, in 16 to 23 ns at p50 and 23 to 56 ns at p99. A repeat offence doubles the timeout, and `ban_after` with `ban_for` bans a key boxed that many times.
- **Bans** (`ban::BanList`): exact ends checked against the clock, swept by an expiry wheel, saved to a file and loaded again (`save`, `load`). `edgefront limits` checks bans at accept. Its admin API adds `POST /ban?addr=IP&for=SECONDS`, `POST /unban?addr=IP` and `GET /bans`, the bans survive a reload, and with `EDGEFRONT_BANS_FILE` they survive a restart.
- **Listener-wide rates** (`listener::ListenerLimits`, `[listener]` in a `--limits` file): `conn_rate`, `request_rate` and `max_in_flight` for the whole entry point, one CAS each, before any rule. A refused connection is closed before its handshake; a request over the rate gets 429, and one past the in-flight cap 503.
- **Overload mode** (`overload`): `[overload]` in the `--limits` file samples Linux's pressure stall information (`cpu.pressure`, `memory.pressure`, `memory.current` against `memory.max`) every second. It steps the limits down to a half or a quarter as CPU or memory pressure passes its thresholds, and back up after a dwell with hysteresis. Under synthetic CPU saturation, overload mode held the good clients' p99 to 0.23 to 0.25 ms against 20 to 225 ms without it ([docs/benchmarks/overload.md](docs/benchmarks/overload.md)).
- **Connection quotas** (`conn_quota`): `[connection_quota] max_requests` and `max_bytes` close an HTTP/1.1 keep-alive connection with `Connection: close`, or an HTTP/2 one with GOAWAY, after its quota.

`examples/penalty_box.sh` runs a boxed client, its ban, a connection quota, a ban through `edgefront limits` that survives a reload and expires on time, and overload mode. CI runs it.

### Shadow mode and policy replay

- **Shadow mode** (`shadow`): `mode = "shadow"` on an HTTP rule decides every request as it would if it enforced, counts the ones it would refuse and keeps sampled examples, but refuses none. `mode = "off"` skips the rule. The proxy watches its `--limits` file, and a change that only moves rules between `enforce`, `shadow` and `off` applies in place within a second, keeping every table and counter. Promotion is one word, and a key that spent its bucket while shadowed is refused the moment the rule enforces. `edgefront check` warns (`http-shadow-shadowed`) about a shadow rule that a stricter enforcing rule before it hides.
- **Recording** (`record`): `[recording] dir = "rec"` writes every decision as a 32-byte record: the time, the rule, the cost, the outcome and a keyed 128-bit hash of the key, so a recording holds no key. Records go into a bounded ring flushed every second, then into rotating files.
- **Replay** (`replay`, `edgefront ctl limits replay --recording rec --policy candidate.toml [--json report.json]`) runs a recording through candidate rules on a virtual clock. It reports, per rule, the refusals before and after and how many flipped, then every key whose outcome changed. An hour of traffic, 10,000,000 requests, replays in under 1.1 s; recording costs at most 68 ns a request ([docs/benchmarks/shadow-replay.md](docs/benchmarks/shadow-replay.md)).

`examples/shadow_replay.sh` records traffic under a shadow limit, replays it against the same and a tighter policy, and promotes the limit. CI runs it.

### Migrating from pacer

pacer is fully ported, and `legacy/pacer` is deleted (commit 54a2d6f). Its history stays reachable: `git log -- legacy/pacer` lists every commit that touched it in this repository, and `git log ff1d5f6^2` lists its own 36 commits from before the merge; `git checkout 54a2d6f^ -- legacy/pacer` brings the C back to build it. To move a pacerd deployment to `edgefront limits`:

- **The config file is unchanged.** A pacerd.conf loads as it is, with pacerd's messages and line numbers for its mistakes; `edgefront limits -c pacerd.conf -t` is `pacerd -t`, and `edgefront check pacerd.conf` adds the lints. `edgefront check --print pacerd.conf` writes the same config as the TOML limiter section, which also takes `RateSpec` rates, quotas and the address policy. pacer's example is `examples/limiter/pacerd.conf`.
- **pacerctl is `edgefront ctl limits -s SOCKET`**, with the same `stats`, `ping`, `reload` and `drain`; `stats` prints the same lines. The admin socket speaks HTTP instead of pacerd's line protocol, so a script that wrote to the socket itself moves to `ctl` or to `curl --unix-socket SOCKET http://edgefront/stats`.
- **The log lines, counters, exit codes and signals are pacerd's**: SIGHUP reloads in place, SIGTERM drains, and a client keeps its debt across a reload as it did.
- **What pacer did not have:** `top` and `client` in `ctl`, connection quotas, the lints of `edgefront check`, and [address policy](#address-policy).
- **libpacer users** move to `edgefront-limiter`: the same algorithms with the same answers, held to libpacer's recorded transcripts by `make difftest-pacer`; the differences are listed in [docs/DESIGN.md](docs/DESIGN.md#porting-pacer-the-limiter-algorithms).

[docs/benchmarks/pacer-port.md](docs/benchmarks/pacer-port.md) compares the two, measured before the deletion. edgefront-limiter makes more decisions per second than libpacer at every workload and thread count, from 1.07 to 2.90 times as many. Through `edgefront limits` a 64-byte round trip has a p99 of 173.1 µs against pacerd's 194.5, and a p50 of 96.0 against 94.0 (medians of three sessions). A tracked client costs 134.4 bytes against libpacer's 130.2. `crates/edgefront/tests/e2e_pacer_retired.rs` runs pacer's own example config through `edgefront limits` and checks that nothing in the build still needs legacy/pacer.

### Limiter config reference

A limiter config is either a pacerd.conf, read exactly as pacerd reads it, or the limiter section of an edgefront config in TOML. The TOML field names are pacerd's directive names, so moving a file over changes its syntax and nothing else; `edgefront check --print pacerd.conf` writes the TOML for you, leaving out values equal to the defaults. `examples/limiter/` holds pacer's example pacerd.conf and a TOML config with daily quotas, and `examples/limiter_config.sh` loads, converts and lints both (CI runs it).

```toml
workers = 2
admin_socket = "/run/edgefront/limiter.sock"

[[listeners]]
name = "api"
listen = "0.0.0.0:8443"
upstream = "127.0.0.1:9443"
max_conns = 4096
per_ip_max_conns = 16
per_ip_conn_rate = "0.5/s burst 30"   # one every two seconds, bursts of 30
per_ip_conn_quota = "10000/day"       # and at most 10,000 in any day
per_ip_bandwidth = "2.5m/s burst 512k"
table_size = 65536
```

Top level:

| field | value | default | meaning |
|---|---|---|---|
| `workers` | 1 to 64 | 1 | worker threads |
| `admin_socket` | absolute path under 108 bytes | none | the admin socket; in TOML the path may contain spaces |
| `drain_timeout` | duration up to `1h` | `30s` | how long open connections may finish at shutdown |
| `log_level` | `debug`, `info`, `warn`, `error` | `info` | |
| `listeners` | 1 to 16 listeners | | in pacerd.conf, `listener NAME { ... }` blocks |

Each listener (`name` is 1 to 31 letters, digits, `_` or `-`, and `listen` and `upstream` are required):

| field | value | default | meaning |
|---|---|---|---|
| `listen`, `upstream` | `a.b.c.d:port` or `[v6]:port`, numeric | | where to accept connections and where to send them |
| `max_conns` | 1 to 1,000,000 | 1024 | open connections across the listener |
| `buffer` | size, `1k` to `1m` | `16k` | buffer per direction per connection |
| `connect_timeout` | duration, `1ms` to `10m` | `5s` | to connect to the upstream |
| `idle_timeout` | duration, `1s` to `24h` | `5m` | a connection with no traffic for this long is closed |
| `min_rate` | `BYTES per DURATION` (window `1s` to `10m`) or `off` | `off` | a connection that moves less than this is closed (slowloris) |
| `per_ip_max_conns` | 0 to 1,000,000 | 0 (no cap) | open connections per client address |
| `ipv6_prefix` | 32 to 128 | 64 | IPv6 clients are grouped by this prefix |
| `per_ip_conn_rate` | rate | none | new connections per client, a token bucket |
| `per_ip_conn_quota` | quota, TOML only | none | new connections per client in a long window |
| `per_ip_bandwidth` | rate, in bytes | none | bytes per second per client |
| `bandwidth` | rate, in bytes | none | bytes per second across the listener |
| `table_size` | 16 to 16,777,216 | 16384 | client addresses tracked at once |
| `table_full` | `deny` or `evict` | `deny` | what a new client gets when the table is full of active ones |

Sizes take `k`, `m` and `g` (powers of 1024) and durations `ms`, `s`, `m` or `h`; in TOML a count or size may also be an integer.

A **rate** is `COUNT/PERIOD [burst N]`, with the burst defaulting to the count. In pacerd.conf the count is a whole number or size and the period is `s`, `m` or `h` (`10/s`, `600/m`, `1m/s burst 256k`). TOML takes those, read as pacerd reads them, and also `RateSpec` text: up to nine decimal places and periods of a number of `s`, `min`, `h` or `day` (`0.5/s`, `90/min`, `2.5/10s burst 5`, `10/day burst 10`). A rate is held as its exact fraction and enforced within 0.1%, or refused with the reason. A period of an hour or more needs a burst here, because without one it is a quota.

A **quota** is `COUNT/PERIOD` with a period of an hour to 366 days and no burst: at most COUNT in any window of that length, on a sliding window counter of 16 buckets (`10000/day`, `1500/6h`; `1.5/h` is 3 in any two hours). A bucket with burst N admits up to N plus the refill in one window, so a quota is the way to hold a whole day to a number. pacerd.conf has no quotas, so a config with one, or with a rate pacerd cannot write, loads and prints as TOML but `LimiterConfig::to_pacerd` refuses it, naming the field.

`edgefront check FILE` lints either syntax and names the line of each finding, including `quota-unreachable` when `per_ip_conn_rate` can never admit as many as `per_ip_conn_quota` in its window.

## Cache (formerly cachet)

cachet is an HTTP caching reverse proxy for the edge, written in Rust. It follows the HTTP caching rules (RFC 9111) so origins control it with ordinary headers, sends one origin request when many clients miss at once, keeps serving stale content while the origin is slow or down when the origin allows it, and removes tagged content from every node with one purge request.

It is a single binary: an S3-FIFO memory cache with a byte budget, an optional crash-safe disk tier, health-checked origins with failover, signed purge propagation between nodes, Prometheus metrics and JSON logs. The design, its trade-offs and the papers and RFCs behind it are in [docs/DESIGN.md](docs/DESIGN.md).

### The cache as a layer on proxy routes

The cache runs as a layer in the proxy's request path (`edgefront_cache::layer::CacheLayer` on the phases in `edgefront_core::filter`), turned on per route by a `[[cache.routes]]` entry. Routes without one bypass it at the cost of one table lookup. cachet's node serves through the same layer, with its origin pool as the upstream. `tests/e2e_cache_layer.rs` puts two edge nodes together from these parts. Each has a cached route and an uncached one, and a purge on one node reaches the other through the signed peer protocol:

```rust
let policies = cache_config.resolve(&proxy_config.routes)?;
let layer = CacheLayer::new(cache, policies, LayerSettings::default(), Arc::new(SystemClock));
let proxy = Proxy::new(&proxy_config).with_filters(layer.route_filters());
```

What the layer costs is measured in [docs/benchmarks/layer.md](docs/benchmarks/layer.md). On a 4-CPU VM, a bypassing route adds no measurable time over a direct upstream call. A 4 KiB hit takes 1.44 µs in-process against cachet 0.1's 1.70 µs. End to end with oha, the layered node serves 150,700 hits/s against cachet 0.1's 143,100.

## Running it

You need Rust 1.88 or newer.

```sh
cargo build --release -p edgefront --bin edgefront
cargo build --release -p cachet --example origin

# A small origin with cacheable routes, on 127.0.0.1:9100.
target/release/examples/origin 127.0.0.1:9100 &

# The cache on :8080, admin API on 127.0.0.1:9090.
CACHET_ADMIN_TOKEN=change-me target/release/edgefront --config examples/cachet.toml
```

The `edgefront` binary takes cachet's flags, environment variables and config file unchanged and prints the same responses and log lines. The `cachet` binary (`--bin cachet`) still builds as the reference it is checked against.

`examples/cachet.toml` lists every setting with its default. Secrets are read only from the environment: `CACHET_ADMIN_TOKEN` enables `POST /purge` and `PUT /eviction` (which switches the memory tier between `s3fifo`, `sieve` and `wtinylfu` while it serves, keeping every object; `cache.eviction` sets it at start) and `POST /disks/exclude` and `/disks/include` (which take one disk of the disk tier out of use, or put an excluded one back empty, named by `{"disk": n}` or `{"path": "..."}`; `GET /disks` lists every disk's state, errors and contents, and the progress of the rebalance that moves objects to a disk added or included again, at up to `rebalance_bytes_per_sec`), and `CACHET_CLUSTER_SECRET` (at least 32 bytes) signs purges between peers. `edgefront --check-config <file>` validates a config without starting.

To run two nodes and the origin in containers:

```sh
cd examples/compose
CACHET_ADMIN_TOKEN=change-me CACHET_CLUSTER_SECRET=$(openssl rand -hex 32) docker compose up --build
```

## Reading a response

Every response says what the cache did in a `Cache-Status` header (RFC 9211):

```console
$ curl -s -o /dev/null -D - localhost:8080/static/logo | grep -i cache-status
cache-status: edge-1; fwd=miss; fwd-status=200; stored; ttl=300
$ curl -s -o /dev/null -D - localhost:8080/static/logo | grep -i cache-status
cache-status: edge-1; hit; ttl=300
```

The origin tags responses with `Surrogate-Key: static`. One request removes every object with that tag, on this node and, when peers are configured, on every peer (the response then also carries the purge id):

```console
$ curl -s -X POST -H "authorization: Bearer change-me" \
    -d '{"tags": ["static"]}' localhost:9090/purge
{"removed":1,"targets":1}
```

The admin listener also serves `/healthz` and `/metrics`.

`examples/demo.sh` runs the release `edgefront` binary (`DEMO_BIN=cachet` for the reference binary) as two nodes in front of the example origin and checks each behaviour as it goes: a stored miss and a hit, a 304 revalidation, 50 concurrent clients making one origin request, a stale copy served while the origin is stopped, and a purge on one node reaching the other. `crates/edgefront/tests/e2e_workspace.rs` runs the same five steps as a test and checks every `Cache-Status` byte for byte. Part of a run:

```
== 3. 50 concurrent requests for a cold URL make one origin request
   statuses: 50 200; responses marked collapsed: 49
   ok: origin saw 1 request for 50 clients

== 4. With the origin down, a stale object is served (stale-if-error)
   GET /news       -> 200  cache-status: edge-a; fwd=miss; fwd-status=200; stored; ttl=2
   origin stopped
   GET /news       -> 200  cache-status: edge-a; hit; ttl=-1; fwd=stale; detail-origin=connect; detail=stale-if-error
   ok: served 'headlines, edition 1' from the stale copy
   GET /static/never-cached -> 502  cache-status: edge-a; fwd=miss; detail=connect

== 5. A purge on edge-a reaches edge-b
   POST edge-a /purge {"tags": ["static"]} -> {"id":"0bc78fbc7543cd09f3c8c9abd9b4f02e","removed":2,"targets":1}
   GET /static/tagged -> 200  cache-status: edge-a; fwd=miss; fwd-status=200; stored; ttl=300
   GET /static/tagged -> 200  cache-status: edge-b; fwd=miss; fwd-status=200; stored; ttl=300
   ok: both nodes fetched the object again after one purge request
```

## When the origin, a node or a peer fails

When an origin refuses connections or times out, the request moves to the next configured origin, and after three consecutive failures the origin is skipped until health checks see it recover. If the origin fails or returns 500, 502, 503 or 504 and a stale copy is within its `stale-if-error` window, the stale copy is served; otherwise the client gets 502 or 504. Inside the `stale-while-revalidate` window, clients get the stale copy at once while one background request refreshes it.

When many clients miss on the same object, one request goes to the origin and the rest wait for it. If the first client disconnects, the fetch carries on for the others. Responses that are `private` or set cookies are never shared between waiting clients.

With the disk tier on, a crash leaves each record whole or absent. The tier is an append-only log of checksummed segments, and on restart the node cuts off a torn last record and serves what remains, so it comes back warm. A test kills the binary with SIGKILL and checks this. After a clean shutdown the index is loaded from a snapshot instead of a scan: a million objects are ready in about 0.16 s.

The disk tier can span several drives: list them as `[[cache.disk.devices]]` (path, `max_bytes`, optional `weight`) instead of one `path`. Objects are spread by weighted rendezvous hashing of their key, each drive gets its own read and write queues so a slow one cannot stall the others, and a drive that returns five I/O errors within ten seconds is excluded: its objects become misses and new ones go to the other drives, with nothing else moving. When a drive is added, or an excluded one is put back with `POST /disks/include`, its share of the objects, 1/N with N equal drives, is copied to it in the background at up to `rebalance_bytes_per_sec` while every object stays readable. `examples/multidisk.sh` shows it under load: four disks within 2.5% of even by bytes, one failing (excluded in about 35 ms, with only its objects fetched again), repaired and included, and a fifth added, to which 20.1% of the objects move; every answer is a 200. CI runs it. Reads scale with the drives: in `bench/disk-read.sh`, four loop devices capped at 16 MiB/s each served 3.76 to 3.85 times the hit throughput of one ([docs/benchmarks/disk-read.md](docs/benchmarks/disk-read.md)). See [docs/DESIGN.md](docs/DESIGN.md#surviving-a-restart-the-disk-tier).

A purge is signed and sent to every peer. Peers check the signature before parsing, refuse old or replayed messages, and relay new ones once, so a purge reaches nodes the first node cannot reach directly. A peer that is down is retried with backoff for ten minutes. A fetch that started before a purge does not put the old response back.

Malformed requests get 400, oversized heads 431, long targets 414, oversized bodies 413, and request loops 508. Malformed origin responses become 502 and are never stored.

## Tiered caching

With `[tier]`, nodes find each other with SWIM over HMAC-signed UDP and spread the keys between them by weighted rendezvous hashing. A miss on a node that does not own the key goes to its owner, and `[[tier.shields]]` sends the owners' misses on to a shield. Each object then reaches the origin once however many nodes are asked for it. A key that gets hot (`hot_rate`, 50 requests a second by default) is pushed by its owner to its two runners-up, and kept by every node that sees it hot.

```toml
[tier]
gossip_listen = "10.0.0.1:7946"
seeds = ["10.0.0.2:7946"]     # one live member is enough to join
weight = 1.0                  # this node's share of the keys
hot_rate = 50
[[tier.shields]]
path_prefix = "/"
nodes = ["shield-1"]
```

It needs `CACHET_CLUSTER_SECRET`. `examples/tiered.sh` starts five edges and a shield and prints the origin's request counts: 20 concurrent requests for one cold URL over the five edges make one origin request, and 1,000 requests for 200 objects make 200. After an edge is killed with SIGKILL, the others notice within about 2 s, and its keys are fetched again from the shield. In `tests/tier.rs`, with ten nodes, a Zipf 1.0 trace offloads 97.5% of requests (82.7% without tiers), and killing a node moves only its own keys, under 10% of them. `/metrics` counts owner and shield fetches, fallbacks, hot promotions and demotions, and members. See [docs/DESIGN.md](docs/DESIGN.md#tiers-owners-a-shield-and-hot-keys-over-swim).

## Compression, shared dictionaries and Early Hints

With `[cache.compression] enabled = true`, a stored text-like response (HTML, CSS, JavaScript, JSON, XML, SVG, WebAssembly) of at least 256 bytes is compressed after it is stored, off the request path, into br, zstd and gzip. Each is kept as its own variant of the URL and chosen by Accept-Encoding, so a URL holds at most four variants however clients spell the header. A client without Accept-Encoding, or one that accepts none of them, gets the response as the origin sent it. A response that offers itself with `Use-As-Dictionary` is also kept as a shared dictionary (RFC 9842): a later request that holds it (`Available-Dictionary`) and accepts `dcb` or `dcz` gets its fresh copy compressed against it. With `early_hints = true`, a stored HTML page that must be revalidated or fetched again first sends its preload links as `103 Early Hints`, so the browser starts on the page's styles and scripts during the origin's think time.

```toml
[cache]
early_hints = true            # 103 from stored HTML's preload links (HTTP/1.1 clients)

[cache.compression]
enabled = true
min_bytes = 256
brotli_quality = 5            # zstd_level = 3, gzip_level = 6
queue_limit = 64              # compression jobs at once; past it, compression is skipped
dictionary_max_bytes = 4194304
dictionary_max_ttl_secs = 2592000
```

`examples/compression.sh` runs the release binary in front of the example origin. It loads a 160 KiB JavaScript bundle, then its next release twice, and prints the bytes on the wire: 163,532 as identity, 24,934 as br and 24,378 as gzip without the dictionary, then 892 as dcb and 965 as dcz with it, 96% under brotli. `/metrics` reports per coding the bytes in and out, the time spent per MiB (in a release build here about 9 to 13 ms for br, 15 ms for gzip, 1.5 to 2 ms for zstd, 2 ms for dcb and 1.4 ms for dcz), a compression ratio histogram, and the compressions skipped because the queue was full. In `tests/compression.rs`, the 103 reaches the client 0.2 to 1.0 ms after the request, while the page's revalidation takes 300 ms at the origin. Routes that do not compress keep cachet 0.1's raw Vary matching. See [docs/DESIGN.md](docs/DESIGN.md#compressed-variants-shared-dictionaries-and-early-hints).

## Image variants

With `[cache.images] enabled = true`, a request for a cached image may ask for another size and format in its query: `width`, `height`, `dpr`, `fit` (`scale-down`, `contain`, `cover`, `fill`), `quality` and `format` (`auto`, `avif`, `webp`, `jpeg`). `width=auto` and `dpr=auto` read the `Sec-CH-Width` and `Sec-CH-DPR` client hints. The origin is asked for the plain URL, and the source is cached under it, shared with plain requests. The cache decodes the source (JPEG, PNG or WebP), resizes it and encodes it as AVIF, WebP or JPEG. `format=auto` picks the format the client's `Accept` prefers among those it names, AVIF before WebP before JPEG when their weights tie, and the response varies on `Accept`. Each output is stored once under its own key, with sizes in device pixels and the quality resolved, so `width=400&dpr=2` and `width=800` are one variant, and a hit does no decode. Purging the source, by URL or by one of its surrogate keys, purges every variant made from it. Options that do not validate get a `400`.

Transforms run on a bounded worker pool, one per core by default with four waiting per worker. A transform is refused, and the original served, when the pool is full, the source is over 50 megapixels (read from its header before anything is decoded), or the transform uses more than its CPU budget, 200 ms of thread CPU time by default. `Cache-Status` names the refusal (`detail=image-refused-cpu`, `-pixels`, `-busy`, `-unsupported` and so on).

```toml
[cache.images]
enabled = true
workers = 0                   # transforms at once; 0 for one per core
cpu_budget_ms = 200
max_source_pixels = 50000000
avif_quality = 60             # webp_quality = 80, jpeg_quality = 85
```

`examples/images.sh` runs the release binary in front of the example origin and asks for one 1600 x 1067 JPEG of 217,139 bytes at `width=800` as three clients would: one that takes AVIF, one that takes WebP and one that takes only JPEG. It got 5,112 bytes of AVIF, 13,064 of WebP and 47,985 of JPEG, each 800 x 534, from one origin fetch. The same three requests again are hits with no transform. A purge of the source URL makes the next request transform again from a fresh fetch. `/metrics` reports transforms by format, source and output bytes, the bytes saved, a histogram of each transform's CPU time and refusals by reason (`cachet_image_*`). In `tests/image.rs`, WebP at luma SSIM 0.95 is 73.3% smaller than the source JPEGs over the fixture set, and 37.1% smaller than the same encoder's JPEG at that SSIM. On one core of a 2.3 GHz Xeon, a 2-megapixel JPEG to WebP at 1,024 px takes 24 ms at the median and 27 to 37 ms at p99 over 1,000 runs. See [docs/DESIGN.md](docs/DESIGN.md#the-media-pipeline-image-variants).

## Eviction and disk admission

The memory tier evicts with S3-FIFO by default, or SIEVE or W-TinyLFU (`[cache] eviction`, and `PUT /eviction` switches it while the node serves, keeping every object). The disk tier writes every miss, or with `[cache.disk] admission = "second-hit"` only an object asked for a second time within a window, which keeps one-hit objects off the disk. [docs/benchmarks/eviction.md](docs/benchmarks/eviction.md) compares the policies and the filter on three public CDN traces of 45 to 208 million requests: S3-FIFO leads on Wikimedia's by 4.3 to 7.4 points of hit ratio over LRU, and second-hit cuts writes by 42 to 83% for under a point of byte hit ratio from 0.3% of the footprint up.

`cache_sim` replays a trace in libCacheSim's oracleGeneral format or in CSV through every policy at several cache sizes and prints hit ratio, byte hit ratio and writes per policy and size (`cache_sim --help`). `examples/cache-sim.sh` downloads two small public traces from libCacheSim's repository, pinned to a commit and checked by SHA-256 (2.7 MB of CloudPhysics block I/O and the first 8 MiB of Twitter's cache cluster 52), prints the policy table for each at 0.1 to 10% of the footprint, and checks that S3-FIFO beats LRU at every size on the Twitter trace and that second-hit cuts writes everywhere. It takes about 2 seconds once built; CI runs it. `examples/cache-sim.sh TRACE [cache_sim options]` runs the same tables on a trace of your own. Part of a run:

```
== 3. The policy table: Twitter cluster 52 (CSV) at 0.1%,0.3%,1%,3%,10% of the footprint
footprint: 39346 objects, 7.8 MiB in 200000 requests
policy    admission  size     cache  hit ratio  byte hit ratio  writes   written
s3fifo    all        1%    80.0 KiB     0.5949          0.5536   81017  17.5 MiB
s3fifo    all        10%    800 KiB     0.7371          0.7276   52570  10.7 MiB
lru       all        1%    80.0 KiB     0.5876          0.5610   82483  17.2 MiB
lru       all        10%    800 KiB     0.7195          0.7040   56102  11.6 MiB
sieve     all        1%    80.0 KiB     0.5944          0.5557   81124  17.4 MiB
sieve     all        10%    800 KiB     0.7310          0.7206   53792  10.9 MiB
wtinylfu  all        1%    80.0 KiB     0.5600          0.5165   84569  15.0 MiB
wtinylfu  all        10%    800 KiB     0.7263          0.7116   54735  11.3 MiB
   ok: S3-FIFO, the memory tier's default, has a higher hit ratio than LRU at every size
```

On those two traces second-hit cuts writes by 50 to 58% (CloudPhysics) and 29 to 52% (Twitter). The Twitter slice is only 200,000 requests, so the first request of each object, which the filter never stores, is a large share of it: there the byte hit ratio falls by up to 5.7 points at 10% of the footprint, against at most 0.5 on Wikimedia's 207.6 million requests. See [docs/DESIGN.md](docs/DESIGN.md#simulating-eviction-on-traces).

## How fast the hit path is

On an Apple Silicon laptop (16 cores) that was also running other work (load average around 70), so read these as lower bounds. Reproduce with `cargo bench` and `examples/load.sh`.

In-process, with criterion:

| Benchmark | Time |
|---|---|
| Parse a five-directive Cache-Control header | 126 ns |
| Freshness decision for a stored object | 20 ns |
| Memory store lookup among 10,000 objects | 48 ns |
| Full cache hit through the request handler, 4 KiB body | 1.28 µs |

End to end with [oha](https://github.com/hatoo/oha), 64 connections for 10 seconds, release build, oha, cachet and the origin on the same machine:

| Run | Requests/s | p50 | p99 |
|---|---|---|---|
| Origin directly, 4 KiB body | 138,517 | 0.31 ms | 2.97 ms |
| Cache hits through cachet, 4 KiB body | 148,923 | 0.33 ms | 2.17 ms |
| Cache misses through cachet, every URL new | 63,423 | 0.82 ms | 4.20 ms |

Hits through cachet run at about the rate of the in-memory origin serving the same bytes, which suggests the load generator and the loopback stack set the limit here rather than the cache. In the collapsing run, 250 clients requested a cold URL that takes 300 ms at the same moment; the origin saw one request, and `cachet_collapsed_requests_total` counted 249 waiters.

## Benchmarking against other caches

`crates/edgefront-bench` is the benchmark harness every track uses: an open-loop load generator that measures each response from its scheduled send time, TOML scenarios under `bench/scenarios/`, and a runner that starts edgefront, Varnish, NGINX, HAProxy, Envoy, Apache Traffic Server and Envoy with envoyproxy/ratelimit in containers pinned by digest (`bench/targets/`), each on its own CPUs behind the same origin. Each run writes a result per target, checked against `bench/schema/result.schema.json`, with throughput, p50, p99 and p99.9, the hit ratio seen at the origin, peak RSS and memory from the target's cgroup, CPU seconds and image size, and a Markdown report.

```sh
examples/bench.sh                     # cache-hit against edgefront and Varnish, then the report
cargo run --release -p edgefront-bench -- run --scenario bench/scenarios/web-mix.toml \
    --targets edgefront,varnish,nginx,haproxy,envoy,ats --out target/bench/web-mix
cargo run --release -p edgefront-bench -- report --results target/bench/web-mix --out report.md
```

The runner needs Docker and builds the edgefront and harness images from `bench/Dockerfile` the first time. On a 16-core arm64 Mac, `examples/bench.sh` takes under two and a half minutes with the images built. [docs/DESIGN.md](docs/DESIGN.md#the-benchmark-harness) explains how it measures, and `bench/targets/README.md` how each product is configured.

The first published comparison is [docs/benchmarks/2026-11-baseline.md](docs/benchmarks/2026-11-baseline.md): edgefront, Varnish, NGINX and Apache Traffic Server on the cache-hit, cache-miss, mixed and large-object scenarios, with the proxy track's steer-against-edgefront table and the limiter track's C-against-Rust tables. `examples/bench-report.sh` regenerates it from the raw results.

Pull requests that touch the crates run the regression gate (`bench/gates.toml`, `.github/workflows/bench.yml`). It runs edgefront ten times beside ten runs of the change's base commit, alternating on the same runner, and fails when p99 or requests per CPU second is worse by more than 5% at p < 0.01 (one-sided Mann-Whitney U). It also fails when the binary or the image grows past its fixed ceiling. [docs/DESIGN.md](docs/DESIGN.md#the-regression-gate) explains why it compares on the same runner.

## Where it stops

HTTP/1.1 only; no TLS, HTTP/2 or HTTP/3, and plain HTTP to origins and peers. 103 Early Hints (`early_hints`) go to HTTP/1.1 clients only. Objects are kept in memory up to the per-object limit (8 MiB by default), and a fill over 64 KiB streams to every waiting client as it arrives. Larger responses are cached as 1 MiB slices (`slice_bytes`), served whole or by range from them, and missing slices are fetched with `Range`. Up to 16 byte ranges are served per request, as one range or as `multipart/byteranges`. Purge propagation costs O(N²) messages for N nodes, which suits tens of nodes, and a peer that is down for longer than the ten-minute window misses the purge. Queued purge deliveries are lost on shutdown. See [docs/DESIGN.md](docs/DESIGN.md#what-it-does-not-do-well) for the full list.

## Checking a change

`examples/limiter_config.sh` is the limiter config's demo: an old pacerd.conf and a new TOML config with daily quotas, loaded, converted and linted by `edgefront check`. CI runs it, and `crates/edgefront/tests/e2e_limiter_config.rs` runs it under `make test`.

`make check` is the gate: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and the tests under cargo-llvm-cov, where `scripts/coverage.sh` holds every crate to at least 90% line coverage on its own sources, and the workspace too. `make audit` runs cargo deny on the workspace and on each fuzz crate, cargo audit on every lockfile, and `scripts/direct-deps.sh`, which requires exact pins and allows at most 30 direct runtime dependencies across the workspace. `make fuzz` runs every cargo-fuzz target in `crates/edgefront-cache/fuzz`, `crates/edgefront-core/fuzz` and `crates/edgefront-limiter/fuzz`, with the target's dictionary when it has one, and fails on any input that takes over 10 seconds (nightly toolchain; CI's nightly run gives each target 10 minutes, and the limiter's `limiter_config`, `forwarded`, `cidr_list` and `resp` (the Redis protocol's decoder, answer reader and connection loop) 30, while pushes and pull requests give each target 60 seconds). `make tsan` runs each crate's unit tests and its concurrency tests under ThreadSanitizer, one crate at a time (`make tsan-<crate>` for one; nightly with rust-src). `scripts/verify-history.sh` runs `make check` on every commit of the branch and prints each one's lowest crate coverage. CI runs all of these, with one ThreadSanitizer job per crate, builds on Rust 1.88, runs the demo and builds the container image, which runs as a non-root user.

`make difftest-cache` holds the cache to cachet 0.1, the binary from before the workspace split. It replays 50,000 generated requests against both binaries on one logical clock, and diffs each response's status, headers except `Date` and body SHA-256, and the origin requests it took. `DIFFTEST_ARGS="--log FILE"` replays a recorded log instead, and `edgefront-difftest cache-record --seed N` writes the log a seed generates. The run and `make test` need libfaketime (`apt install libfaketime`). See [docs/DESIGN.md](docs/DESIGN.md#checking-the-cache-against-cachet-01).

The `conformance` workflow runs the open [http-cache-tests](https://github.com/http-tests/cache-tests) suite against the binary as a shared cache, on GitHub's runner only, with the suite pinned to a commit (`tests/conformance.rs`). 177 of its 179 required tests and 137 of 151 optimal ones pass; every other result is listed with its reason in `tests/conformance/allowlist.toml`, and the job fails when a result changes either way. See [docs/DESIGN.md](docs/DESIGN.md#conformance-the-http-cache-tests-suite).

steer's differential suite still runs, against steer built from the last commit that had `legacy/steer` (`STEER_REV` in the Makefile; `make steer-src` extracts it into `target/steer-src`, which needs the commit's history and Go): `make difftest` diffs 10,000 generated configs and 100,000 generated requests between steer and the Rust crates, `make difftest-balancer` diffs the pick sequences of 1,000 seeded balancing scenarios of 10,000 requests each (health changes, ejections, priority spill and panic included) between steer's `balancer.LB` and `edgefront_proxy::balancer::Balancer`, `make difftest-resilience` diffs every ejection, multiplier, retry decision, backoff and budget balance on 5,000 generated failure traces and 5,000 request traces (every hundredth of 100,000 requests) between steer's outlier detector and retry code and `edgefront_proxy::outlier` and `edgefront_proxy::retry`, and `make e2e-steer` runs the end-to-end HTTP/1.1 cases against a live steer as well as the edgefront binary, and the end-to-end balancing run against steer's balancer. The difftest workflow runs all four on every push. The `failover-drill` job runs `examples/failover.sh` against edgefront and fails unless it keeps 100.00% of requests in all four phases with the resilience features on.

The `difftest-pacer` job of the difftest workflow holds the pacer port to what libpacer and pacerd answered, recorded before legacy/pacer was deleted, on each push to main: `make difftest-pacer` checks one million operations and the golden transcripts, pacerd's config reader on its whole corpus and 2,000 mutants, and pacer's 23 integration scenarios (the traffic scripts in `tests/pacer_scripts`) against `edgefront limits`, each against pacerd's recorded transcript. `make test` runs all of these too.

## License

MIT. See [LICENSE](LICENSE).
