# What mirroring to a slow shadow costs the primary

Proxy week 8 (#98) set this target: mirrored requests never affect the primary response, or its p99, by more than 2%. The tests already show the first half. A slow or dead shadow never holds up a primary (`crates/edgefront-proxy/tests/mirroring.rs`, `crates/edgefront/tests/e2e_routing.rs`). This page measures the second half on a release build under fixed-rate load.

The first measurement (7 December 2026) missed the target by far. Mirroring 10% of requests to a shadow slower than the mirror's timeout raised the primary's p99 by a median of 35%, and mirroring every request raised it by 96%. Each copy that timed out closed its HTTP/1.1 connection, and the next copy opened another.

Since 8 December each mirror has its own bounded set of connections to the shadow, and a copy that times out keeps its connection for the late answer (see [What changed](#what-changed)). Re-measured over 20 interleaved rounds on 8 December, the primary's p99 change against the same round's baseline had a median of −13% in both mirrored modes, with 95.9% confidence intervals of −39% to +1.5% at 10% and −36% to +8% at 100%. That host was too noisy to show 2%: the baseline's own p99 ranged from 214 to 994 µs.

On 12 December the same 20 rounds ran on a quieter host, where the baseline's p99 ranged only from 143 to 170 µs, and a real cost shows:

- **Slow shadow.** The median p99 change is +5.2% at 10% mirrored (interval −0.5% to +7.6%) and +2.4% at 100% (+1.0% to +6.4%). At 100% the interval excludes zero, and both intervals reach well past 2%.
- **A shadow that answers at once**, the control, now also 20 rounds: +6.1% at 10% (+2.2% to +10.7%) and +9.6% at 100% (+8.0% to +17.6%). Mirroring every request to a healthy shadow costs the primary about 10% of its p99 and 13.6 µs of proxy CPU per request.

So the week's target of at most 2% on the primary's p99 is not met. [What is left](#what-is-left) says where the cost goes and what #98 keeps to cut it.

Since 13 December, copies to an HTTP/1.1 shadow run on a thread of their own instead of the primaries' workers ([Copies off the workers](#copies-off-the-workers-13-december)). The host available that day was too noisy to show whether that helps: the baseline's p99 ranged from 166 to 511 µs, and an interleaved comparison of the builds before and after the change could not tell them apart. Sampling each proxy thread's CPU does show what the thread changed ([Refused before it is built, and where a copy's CPU goes](#refused-before-it-is-built-and-where-a-copys-cpu-goes-13-december)): with every request mirrored to a fast shadow, the workers used about 14 µs more per request than with no mirror before, and no more after. A copy the shadow has no connection for is now refused before anything of it is built. Since 14 December the copy path has a `perf` profile, and copies handed to the mirror's thread are gathered so it wakes once for a few of them, which cut its CPU per copy by 22% ([Profiled, and copies gathered](#profiled-and-copies-gathered-14-december)).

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

## Refused before it is built, and where a copy's CPU goes (13 December)

`MirrorTarget::send` became `MirrorTarget::reserve`. It runs on the primary's worker once the request is sampled and has its place under `max_in_flight`, with the primary's headers: the proxy's shadow cluster picks the endpoint there and leases its connection. Only when that succeeds is the copy's head cloned and its host rewritten, and the `Reserved` it returns frames and sends the copy on the mirror's thread. Before, the worker cloned the headers, rewrote the host, built the body's queue, framed the copy and boxed its future, and only then did the lease refuse it. At 100% to the slow shadow, 97% of sampled requests are refused this way. `mirror::tests::the_target_takes_room_before_the_copy_is_built` checks that the target is asked with the primary's headers, before the suffix, and that only copies it took room for are built and handed to it.

Without `perf`, the 13 December host could still show where a copy's CPU goes. [sample.py](data/mirroring/2026-12-13/reserve/threads/sample.py) read each proxy thread's CPU time from `/proc/<pid>/task/*/stat` once a second while the fast-shadow control ran 3 rounds of no mirror and 100% mirrored ([scenario](data/mirroring/2026-12-13/reserve/threads/scenario.toml)). It ran once on the build before the mirror's thread (860b15a) and once on this change, whose HTTP/1.1 copies run on the same thread as 69c57b9's. A run is about 100,000 requests, and a tick is 10 ms:

| build | mode | workers (ticks per run) | mirror thread (ticks per run) |
|---|---|---:|---:|
| before | no mirror | 673, 741, 755 | |
| before | fast shadow, 100% | 843, 873, 873 | |
| after | no mirror | 733, 767, 742 | |
| after | fast shadow, 100% | 672, 741, 684 | 148, 181, 153 |

Before, mirroring every request added about 140 ticks to the workers, 14 µs per request. After, the workers used no more than with no mirror, and the copies' 15 to 18 µs per request ran on the mirror thread. The total a copy costs did not fall. On two CPUs that thread still takes its CPU from the same cores, at the scheduler's normal priority: lowering one thread's priority needs unsafe code or a new dependency, and the direct dependency budget is full.

Both scenarios ran again with this change, 20 rounds each ([data/mirroring/2026-12-13/reserve](data/mirroring/2026-12-13/reserve)), on a host quieter than the morning's but noisier than 12 December's:

| scenario | mode | median p99 change | 95.9% interval | rounds worse than the baseline | proxy CPU (µs per request) | baseline p99 range (µs) |
|---|---|---:|---:|---:|---:|---:|
| slow shadow | no mirror | | | | 77.4 | 138 to 232 |
| slow shadow | 10% | +0.9% | −3.4% to +4.5% | 12 of 20 | 79.3 | |
| slow shadow | 100% | +2.6% | −1.3% to +14.3% | 12 of 20 | 78.2 | |
| fast shadow | no mirror | | | | 74.3 | 129 to 313 |
| fast shadow | 10% | +4.2% | −7.1% to +12.1% | 11 of 20 | 78.4 | |
| fast shadow | 100% | +4.8% | −7.7% to +9.8% | 12 of 20 | 90.8 | |

The medians are below 12 December's, and every interval now reaches below zero, but they are two to four times as wide, so the 2% target is neither met nor ruled out. p50 moved by at most 6 µs. The copies' total CPU, 16.5 µs per request at 100% to the fast shadow, is now the larger part of what is left.

## Profiled, and copies gathered (14 December)

`perf` was available on 14 December's host (same 4-vCPU VM shape, rustc 1.97.0, release build), so the copy path has a profile. The fast-shadow control at 100% ran with `perf record -e cpu-clock -F 2999` attached to the proxy for 10 s of a 15 s run ([record.sh](data/mirroring/2026-12-14/perf/record.sh), [scenario](data/mirroring/2026-12-14/perf/scenario.toml)), and `strace -c` counted the mirror thread's system calls for 5 s of another ([strace-mirror-thread.sh](data/mirroring/2026-12-14/syscalls/strace-mirror-thread.sh)). This host was noisy, so its absolute numbers are higher than 12 December's: a copy cost about 30 µs on the mirror thread during the profile.

- **Two thirds of a copy is in the kernel** ([by thread](data/mirroring/2026-12-14/perf/before-by-thread.txt)): 2,892 of the mirror thread's 4,547 samples. A copy already makes the fewest calls HTTP/1.1 allows, one `writev` for the request and one `recvfrom` for the answer, and on loopback the `writev` also carries the shadow's receive path (`loopback_xmit`, `net_rx_action`).
- **The rest is spread thin** ([symbols](data/mirroring/2026-12-14/perf/before-mirror-thread.txt)): `malloc` and `free`, `Bytes` drops, tokio's I/O registration and wakers, hyper's response parser and its client dispatch channels, each 1 to 3% of the thread. No single function is worth rewriting.
- **Waking costs as much as a call** ([before](data/mirroring/2026-12-14/syscalls/before.txt)): for 24,134 copies the thread made 14,980 `epoll_wait` calls, 0.62 a copy. At 5,000 copies a second it ran out of work after nearly every copy, slept, and was woken by the next copy's spawn, a wake-up the worker paid for with a write to the runtime's eventfd. A sleep and a wake-up on this VM cost several microseconds, mostly in the scheduler (`__schedule`, `schedule_hrtimeout_range_clock`).

So the copies are now gathered. `shadow::copies` returns a `Copies`, which implements the new `mirror::Spawn` trait (`MirrorTarget::runtime` now returns `Option<&dyn Spawn>`; a tokio `Handle` implements it too). A copy handed over goes into a queue, and only the first into an empty queue wakes the mirror's thread. The thread then waits `shadow::GATHER` (1 ms) and starts everything that has arrived as tasks of its own runtime, which needs no wake-up. A copy with less than `shadow::GATHER_FLOOR` (50 ms) left before its deadline is started at once, so gathering never takes more than a few percent of a copy's time. The hand-out runs as a task rather than as `block_on`'s own future: a task spawned from `block_on`'s future made tokio write the driver's eventfd once per copy, which the first try of this change showed ([gather-blockon](data/mirroring/2026-12-14/syscalls/gather-blockon.txt), 0.49 writes a copy).

After the change ([after](data/mirroring/2026-12-14/syscalls/after.txt)), 24,319 copies took 2,748 `epoll_wait` calls, 0.11 a copy instead of 0.62. What remains is 0.25 `write` calls a copy: tokio's timer wakes its own driver when the gather's 1 ms timer is earlier than every other, about once a gather, which costs one call and no sleep.

To measure the CPU, [sample.py](data/mirroring/2026-12-13/reserve/threads/sample.py) read every proxy thread's CPU time, as on 13 December, while the fast-shadow control ran 3 rounds of no mirror and 100% mirrored. The build before the change (01d6405) and this one took turns, four times for the old build and twice for the new. A run is 20 s at 5,000 requests a second, 100,000 requests, and a tick is 10 ms ([data/mirroring/2026-12-14/threads](data/mirroring/2026-12-14/threads), `summary.py` prints them):

| build | mirror thread, ticks per 100% run | median | per copy |
|---|---|---:|---:|
| before | 168, 159, 208, 176, 157, 173, 173, 182, 221, 165, 183, 183 | 174.5 | 17.5 µs |
| gathered, from `block_on` (first try) | 134, 117, 134, 141, 131, 128 | 132.5 | 13.3 µs |
| gathered | 108, 128, 135, 144, 146, 136 | 135.5 | 13.6 µs |

Every run of the change used less of the mirror thread than every run before it: the copies' CPU fell by 22%, about 4 µs a copy. The workers should save a little too, because a gather wakes the mirror's thread once where every copy used to, but their CPU moved by up to ±50 ticks between runs of the same build and mode, so that is not resolved here, and neither is the whole proxy's CPU per request. This host was too noisy for the p99 runs the target needs: the baseline's p99 ranged from 165 to 374 µs across these runs, against 143 to 170 µs on 12 December.

## What is left

The week's target is not met. Mirroring costs the primary's p99 a few percent with a slow shadow and about 10% with a shadow that takes every copy, and in both cases the cost follows the proxy CPU the copies add: 2.5 to 4.4 µs per request with a slow shadow, 13.6 µs with every request mirrored to a fast one. The proxy here runs on two CPUs, and copies are built, written and read on the same workers as the primaries, so a primary that becomes ready while a worker is busy with a copy waits for it. p50 stays where it was, which fits that reading, but no profile has confirmed it yet.

Copies to an HTTP/1.1 shadow have run on a thread of their own since 13 December, and sampling the threads shows their CPU left the workers, but no host quiet enough to show what that does to the p99 has measured it yet. A refused copy no longer builds anything. Since 14 December the copy path has a `perf` profile: two thirds of a copy is the kernel's `writev` and `recvfrom`, already the fewest calls HTTP/1.1 allows, and the user-space rest is spread thin over hyper's client and tokio. Gathering copies cut the mirror thread's CPU per copy by 22% (17.5 to 13.6 µs on that host) by waking the thread once for a few copies.

#98 keeps a task for the rest:
- re-measure both scenarios, and the interleaved comparison of the builds, with 20 rounds on a host as quiet as the 12 December one, and keep the mirror's thread only if it helps;
- if a cost still shows, profile the copies' share of the workers under `perf` with call graphs and cut what is there (the copy's head clone and the hand-over), since the mirror thread's own work is now mostly system calls;
- repeat until the upper bound of each interval is at most +2%.
