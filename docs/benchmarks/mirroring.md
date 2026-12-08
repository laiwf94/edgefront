# What mirroring to a slow shadow costs the primary

Proxy week 8 (#98) set this target: mirrored requests never affect the primary response, or its p99, by more than 2%. The tests already show the first half. A slow or dead shadow never holds up a primary (`crates/edgefront-proxy/tests/mirroring.rs`, `crates/edgefront/tests/e2e_routing.rs`). This page measures the second half on a release build under fixed-rate load.

The first measurement (7 December 2026) missed the target by far. Mirroring 10% of requests to a shadow slower than the mirror's timeout raised the primary's p99 by a median of 35%, and mirroring every request raised it by 96%. Each copy that timed out closed its HTTP/1.1 connection, and the next copy opened another.

Since 8 December each mirror has its own bounded set of connections to the shadow, and a copy that times out keeps its connection for the late answer (see [What changed](#what-changed)). Re-measured over 20 interleaved rounds, the primary's p99 change against the same round's baseline has a median of −13% in both mirrored modes. The 95.9% confidence intervals for that median are −39% to +1.5% at 10% and −36% to +8% at 100%. The cost is no longer measurable on this host. The interval rules out a cost above 1.5% at 10%, but not one up to 8% at 100%, because the host's own run-to-run spread is too wide to show 2% there. [What is left](#what-is-left) covers that.

Measured on a 4-vCPU cloud VM (Intel Xeon @ 2.30 GHz, Linux 6.18, rustc 1.97.0, release build) on 8 December 2026, with nothing else running. Raw results: [data/mirroring](data/mirroring).

```sh
OUT=docs/benchmarks/data/mirroring scripts/bench-mirroring.sh
SCENARIO=crates/edgefront-bench/scenarios/mirroring_fast_shadow.toml \
  OUT=docs/benchmarks/data/mirroring/fast-shadow scripts/bench-mirroring.sh
```

## What runs

`edgefront-bench mirroring` (`crates/edgefront-bench/src/mirroring.rs`) starts `edgefront proxy` in front of two servers:

- a primary origin that answers `GET /obj/1024/mirrored` with 1 KiB at once;
- a shadow that counts each copy as it arrives, then answers 500 after `shadow_delay_ms`.

The proxy runs on CPUs 0 and 1 (`taskset`), and the harness runs on CPUs 2 and 3. The harness is the load generator, the origin and the shadow. Each mode is one configuration of the same route; everything else is the same. The first mode has no mirror and is the baseline. The others mirror 10% or 100% of requests with a 250 ms timeout, `max_in_flight` 4,096 and the default `max_connections` of 128.

The load is open-loop ([`crate::load`](../../crates/edgefront-bench/src/load.rs)):

- 5,000 requests a second on a fixed schedule;
- 64 HTTP/1.1 connections;
- 30 s measured after 5 s of warm-up.

Response times run from each request's due time, so queueing counts. Every run starts a fresh proxy. Round `r` starts at mode `r mod 3`, so each mode runs first, second and third equally often, and drift on the host falls on all three modes alike.

Each run reports:

- the primary's percentiles;
- the copies the shadow received per measured request;
- the proxy's CPU time per measured request (`/proc/<pid>/stat`);
- the proxy's peak RSS (`VmHWM`).

The summary pairs each mirrored run with the baseline run of its own round and takes the p99 change. The confidence interval is for the median of those changes. It is distribution-free: the order statistics `x(k)` and `x(n + 1 − k)` with the largest `k` whose binomial coverage is at least 95% (`mirroring::median_ci`). For 20 rounds those are the 6th and 15th smallest changes, at 95.9%. It assumes only that the rounds are independent, which suits changes as skewed as these.

`crates/edgefront/tests/bench_mirroring.rs` runs a short version against the test build in CI. It checks that every mode answers every request and that each mirrored mode sends the shadow copies.

## A slow shadow: 20 runs of each mode

The shadow holds each copy for 1 s, four times the mirror's timeout, so every copy that is sent times out (`scenarios/mirroring.toml`). Medians of the 20 runs:

| mode | p50 (µs) | p99 (µs) | p99.9 (µs) | proxy CPU (µs per request) | proxy peak RSS (MiB) | copies per request |
|---|---:|---:|---:|---:|---:|---:|
| no mirror | 132 | 347 | 3,024 | 94.5 | 16.7 | 0 |
| slow shadow, 10% | 125 | 268 | 2,314 | 91.7 | 21.4 | 0.026 |
| slow shadow, 100% | 131 | 290 | 2,255 | 96.9 | 21.2 | 0.026 |

Each mirrored run's p99 against the baseline run in the same round:

| mode | median change | 95.9% interval of the median | lowest | highest | rounds worse than the baseline |
|---|---:|---:|---:|---:|---:|
| slow shadow, 10% | −12.8% | −39.0% to +1.5% | −75.8% | +116.4% | 6 of 20 |
| slow shadow, 100% | −13.0% | −35.7% to +8.0% | −66.1% | +238.0% | 6 of 20 |

Before the change (7 December, 8 rounds), the same scenario gave:

| mode | median p99 change | rounds worse than the baseline | proxy CPU (µs per request) | proxy peak RSS (MiB) | copies per request |
|---|---:|---:|---:|---:|---:|
| slow shadow, 10% | +35.1% | 8 of 8 | 99.1 | 23.3 | 0.10 |
| slow shadow, 100% | +95.8% | 8 of 8 | 198.9 | 76.4 | 1.00 |

What changed is how many copies reach a shadow that cannot keep up. The mirror's 128 connections each carry one copy at a time and keep it past the 250 ms timeout until the shadow answers at 1 s. So about 128 copies a second are sent, 0.026 per request, in both modes. The other sampled requests are refused before a copy is built. Those copies cost nothing measurable: the mirrored modes used 92 and 97 µs of proxy CPU per request against the baseline's 94.5, and 21 MiB of peak RSS against 17. No connection is opened or closed after the first 128.

This host was noisier than on 7 December. The baseline's own p99 ranged from 214 to 994 µs across the 20 rounds, against 134 to 271 µs then. The mirrored modes were faster than their round's baseline in 14 of 20 rounds. The method does not explain that, so read it as no measurable cost, not as a gain. Every run answered all 150,000 requests with a 2xx.

## The control: a shadow that answers at once

The same load and modes, but the shadow answers 500 at once, so no copy times out (`scenarios/mirroring_fast_shadow.toml`). This was 6 runs of each mode, 15 s measured:

| mode | p50 (µs) | p99 (µs) | proxy CPU (µs per request) | proxy peak RSS (MiB) | copies per request | median p99 change (96.9% interval) |
|---|---:|---:|---:|---:|---:|---:|
| no mirror | 130 | 245 | 88.7 | 16.6 | 0 | |
| fast shadow, 10% | 122 | 227 | 92.2 | 17.0 | 0.100 | +0.1% (−26.2% to +35.2%) |
| fast shadow, 100% | 122 | 222 | 100.8 | 19.4 | 1.000 | −4.2% (−28.9% to +19.5%) |

Every copy is sent here: a shadow that keeps up never fills the 128 connections. A copy costs about 12 µs of proxy CPU, against 21 µs on 7 December, since copies reuse the mirror's idle connections instead of sharing the cluster's pool. Six rounds give an interval far too wide to resolve 2%.

## What changed

[`edgefront_proxy::shadow`](../../crates/edgefront-proxy/src/shadow.rs) gives each route's mirror its own HTTP/1.1 connections to each shadow endpoint, at most `max_connections` of them (128 by default):

- **Refused early.** `ShadowConns::lease` runs on the primary's path and never waits. It takes an idle connection, or a place to open one. When every connection to the endpoint is busy, it refuses, and the request is not mirrored (`MirrorCounts::refused`). A shadow that cannot keep up is sent what it can take. The rest costs a lock and a counter, not a connect.
- **Kept past the timeout.** A copy past its timeout counts as timed out and gives back its place under `max_in_flight`. With an HTTP/1.1 shadow it keeps its connection for the late answer, for up to `shadow::LINGER` (5 s). Once that answer is read, the connection goes back to the idle list. Only an answer later than that closes the connection.
- **HTTP/2 cancels.** A shadow cluster with `protocol: http2` sends copies as streams on the cluster's few connections. A copy past its timeout has its stream reset, and the connection stays open (`a_slow_http2_shadow_resets_late_streams_on_shared_connections`).

`crates/edgefront-proxy/tests/mirroring.rs` checks over TCP:

- that a slow HTTP/1.1 shadow sees at most `max_connections` connections;
- that refused copies never connect;
- that copies after the late answers reuse those connections;
- that an answer later than the linger closes its connection.

`tests/upstream_tls.rs` checks that copies to a TLS shadow present the cluster's CA, server name and client certificate.

## What is left

At 100% mirroring the confidence interval still reaches +8%. The host's run-to-run spread, not mirroring, sets that width. The baseline's p99 alone varied fivefold across rounds. Narrowing the interval below 2% at 100% needs a quieter host or many more rounds, so #98 keeps a task to re-run this scenario on a dedicated host with enough rounds. The fast-shadow control at 100% needs the same, since its 6 rounds are too few to resolve 2%.
