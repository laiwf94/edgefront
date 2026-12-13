# What mirroring to a slow shadow costs the primary

Proxy week 8 (#98) set this target: mirrored requests never affect the primary response, or its p99, by more than 2%. The tests already show the first half. A slow or dead shadow never holds up a primary (`crates/edgefront-proxy/tests/mirroring.rs`, `crates/edgefront/tests/e2e_routing.rs`). This page measures the second half on a release build under fixed-rate load.

The first measurement (7 December 2026) missed the target by far. Mirroring 10% of requests to a shadow slower than the mirror's timeout raised the primary's p99 by a median of 35%, and mirroring every request raised it by 96%. Each copy that timed out closed its HTTP/1.1 connection, and the next copy opened another.

Since 8 December each mirror has its own bounded set of connections to the shadow, and a copy that times out keeps its connection for the late answer (see [What changed](#what-changed)). Re-measured over 20 interleaved rounds on 8 December, the primary's p99 change against the same round's baseline had a median of −13% in both mirrored modes, with 95.9% confidence intervals of −39% to +1.5% at 10% and −36% to +8% at 100%. That host was too noisy to show 2%: the baseline's own p99 ranged from 214 to 994 µs.

On 12 December the same 20 rounds ran on a quieter host, where the baseline's p99 ranged only from 143 to 170 µs, and a real cost shows:

- **Slow shadow.** The median p99 change is +5.2% at 10% mirrored (interval −0.5% to +7.6%) and +2.4% at 100% (+1.0% to +6.4%). At 100% the interval excludes zero, and both intervals reach well past 2%.
- **A shadow that answers at once**, the control, now also 20 rounds: +6.1% at 10% (+2.2% to +10.7%) and +9.6% at 100% (+8.0% to +17.6%). Mirroring every request to a healthy shadow costs the primary about 10% of its p99 and 13.6 µs of proxy CPU per request.

So the week's target of at most 2% on the primary's p99 is not met. [What is left](#what-is-left) says where the cost goes and what #98 keeps to cut it.

Since 13 December, copies to an HTTP/1.1 shadow run on a thread of their own instead of the primaries' workers ([Copies off the workers](#copies-off-the-workers-13-december)). The host available that day was too noisy to show whether that helps: the baseline's p99 ranged from 166 to 511 µs, and an interleaved comparison of the builds before and after the change could not tell them apart.

Measured on a 4-vCPU cloud VM (Intel Xeon, Linux 6.18, rustc 1.97.0, release build) with nothing else running: 8 December (the earlier run, kept in the tables below for comparison) and 12 December (the current raw results in [data/mirroring](data/mirroring)).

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

The shadow holds each copy for 1 s, four times the mirror's timeout, so every copy that is sent times out (`scenarios/mirroring.toml`). Medians of the 20 runs on 12 December:

| mode | p50 (µs) | p99 (µs) | p99.9 (µs) | proxy CPU (µs per request) | proxy peak RSS (MiB) | copies per request |
|---|---:|---:|---:|---:|---:|---:|
| no mirror | 97 | 153 | 1,258 | 70.4 | 16.4 | 0 |
| slow shadow, 10% | 100 | 159 | 1,199 | 74.8 | 21.4 | 0.026 |
| slow shadow, 100% | 98 | 156 | 1,024 | 72.9 | 21.0 | 0.026 |

Each mirrored run's p99 against the baseline run in the same round:

| run | mode | median change | 95.9% interval of the median | lowest | highest | rounds worse than the baseline |
|---|---|---:|---:|---:|---:|---:|
| 12 December | slow shadow, 10% | +5.2% | −0.5% to +7.6% | −10.4% | +15.7% | 13 of 20 |
| 12 December | slow shadow, 100% | +2.4% | +1.0% to +6.4% | −8.4% | +11.3% | 15 of 20 |
| 8 December | slow shadow, 10% | −12.8% | −39.0% to +1.5% | −75.8% | +116.4% | 6 of 20 |
| 8 December | slow shadow, 100% | −13.0% | −35.7% to +8.0% | −66.1% | +238.0% | 6 of 20 |

The 8 December run's medians were a p99 of 347 µs with no mirror, 268 at 10% and 290 at 100%, with 94.5, 91.7 and 96.9 µs of proxy CPU per request.

Before the change (7 December, 8 rounds), the same scenario gave:

| mode | median p99 change | rounds worse than the baseline | proxy CPU (µs per request) | proxy peak RSS (MiB) | copies per request |
|---|---:|---:|---:|---:|---:|
| slow shadow, 10% | +35.1% | 8 of 8 | 99.1 | 23.3 | 0.10 |
| slow shadow, 100% | +95.8% | 8 of 8 | 198.9 | 76.4 | 1.00 |

The change cut how many copies reach a shadow that cannot keep up. The mirror's 128 connections each carry one copy at a time and keep it past the 250 ms timeout until the shadow answers at 1 s. So about 128 copies a second are sent, 0.026 per request, in both modes, and the other sampled requests are refused before a copy is built. No connection is opened or closed after the first 128, and peak RSS is 21 MiB against the baseline's 16.

The cost left is small but real. On 12 December the baseline's p99 stayed within 143 to 170 µs across the 20 rounds, where on 8 December it ranged from 214 to 994 µs. With that little noise, the mirrored modes were slower than their round's baseline in 13 and 15 of 20 rounds, and the interval at 100% excludes zero. They used 2.5 to 4.4 µs more proxy CPU per request. Every run answered all 150,000 requests with a 2xx.

## The control: a shadow that answers at once

The same load and modes, but the shadow answers 500 at once, so no copy times out (`scenarios/mirroring_fast_shadow.toml`). This was 20 runs of each mode, 15 s measured, on 12 December:

| mode | p50 (µs) | p99 (µs) | proxy CPU (µs per request) | proxy peak RSS (MiB) | copies per request | median p99 change (95.9% interval) | rounds worse than the baseline |
|---|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 97 | 154 | 69.7 | 16.4 | 0 | | |
| fast shadow, 10% | 97 | 161 | 71.9 | 16.8 | 0.099 | +6.1% (+2.2% to +10.7%) | 15 of 20 |
| fast shadow, 100% | 97 | 171 | 83.3 | 19.0 | 1.000 | +9.6% (+8.0% to +17.6%) | 19 of 20 |

Every copy is sent here: a shadow that keeps up never fills the 128 connections. A copy costs about 13.6 µs of proxy CPU at 100% (83.3 against 69.7 µs per request) and about 22 µs at 10%. On 8 December, 6 rounds of this control gave +0.1% (−26.2% to +35.2%, 96.9%) at 10% and −4.2% (−28.9% to +19.5%) at 100%, too wide to resolve anything. With 20 rounds on the quieter host, both intervals exclude zero, and at 100% the lower bound alone is four times the target. p50 does not move; the cost is in the tail.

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

## Copies off the workers (13 December)

Copies used to run as tasks on the proxy's workers, the same two threads that serve the primaries. A copy's task, spawned from a worker, went into that worker's LIFO slot and ran next, and its connection's task woke on the same worker for each write and read. A primary that became ready meanwhile waited behind it.

Now a target can name a runtime for its copies (`MirrorTarget::runtime`). The proxy's HTTP/1.1 shadows use `shadow::copies`: one single-threaded tokio runtime on a thread of its own (`edgefront-mirror`), started on first use and shared by every mirror in the process. A primary's worker still samples the request, takes a lease, builds the copy and tees the body, then hands the copy's task over. Sending it, the shadow connections' own tasks, the deadline and the linger all run on the mirror's thread. HTTP/2 copies stay on the workers, because their streams ride the cluster's pooled connections, which a copy may open and the primaries share.

Tests:
- `mirror::tests::a_target_runtime_carries_the_copy_while_the_primaries_are_busy` blocks the primaries' only thread and checks that the copy is still sent, read and answered on the target's runtime.
- `shadow::tests::copies_run_on_one_thread_of_their_own` checks that every call gets the same thread, with timers and I/O.

The 13 December host was the same 4-vCPU VM shape, release build and 20 interleaved rounds per scenario. It was far noisier than 12 December. The raw results are in [data/mirroring/2026-12-13](data/mirroring/2026-12-13).

| scenario | mode | median p99 change | 95.9% interval | rounds worse than the baseline | baseline p99 range (µs) |
|---|---|---:|---:|---:|---:|
| slow shadow | 10% | +2.3% | −6.9% to +15.8% | 11 of 20 | 170 to 362 |
| slow shadow | 100% | +4.5% | −15.1% to +20.1% | 12 of 20 | |
| fast shadow | 10% | +2.6% | −3.0% to +26.7% | 11 of 20 | 179 to 376 |
| fast shadow | 100% | +8.6% | −2.1% to +30.8% | 14 of 20 | |

The proxy's CPU per request moved by up to ±20 µs between rounds of the same mode, so neither the CPU a copy costs nor the p99 change is resolved here.

To compare the builds directly, a third run interleaved them. Each round ran a baseline on the new build, then 100% mirrored to the fast shadow on the build before the change and on the new build ([scenario](data/mirroring/2026-12-13/ab/scenario.toml): a wrapper given as `--edgefront` started the old binary for the mode with `sample_per_million = 999999`). Paired by round, the new build's p99 against the old one's had a median of +5.0%, with a 95.9% interval of −13.8% to +24.8%, and it was better in 9 of 20 rounds. Its proxy CPU per request was +4.0 µs (−7.7 to +6.7). So on this host the change shows neither a gain nor a cost. Against the round's baseline, the old build gave +2.7% and the new one +5.2%. On 12 December the old build gave +9.6%, which this host's noise also hides.

## What is left

The week's target is not met. Mirroring costs the primary's p99 a few percent with a slow shadow and about 10% with a shadow that takes every copy, and in both cases the cost follows the proxy CPU the copies add: 2.5 to 4.4 µs per request with a slow shadow, 13.6 µs with every request mirrored to a fast one. The proxy here runs on two CPUs, and copies are built, written and read on the same workers as the primaries, so a primary that becomes ready while a worker is busy with a copy waits for it. p50 stays where it was, which fits that reading, but no profile has confirmed it yet.

Copies to an HTTP/1.1 shadow have run on a thread of their own since 13 December, but no host quiet enough to judge that has measured it yet. No profile has been taken either: the 13 December host had no `perf`.

#98 keeps a task for the rest:
- re-measure both scenarios, and the interleaved comparison of the builds, with 20 rounds on a host as quiet as the 12 December one;
- keep the mirror's thread only if it helps;
- profile the copy path under `perf` and cut its CPU per copy;
- repeat until the upper bound of each interval is at most +2%.
