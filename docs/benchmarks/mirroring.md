# What mirroring to a slow shadow costs the primary

Proxy week 8 (#98) set this target: mirrored requests never affect the primary response, or its p99, by more than 2%. The tests already show the first half. A slow or dead shadow never holds up a primary (`crates/edgefront-proxy/tests/mirroring.rs`, `crates/edgefront/tests/e2e_routing.rs`). This page measures the second half on a release build under fixed-rate load.

The first measurement (7 December 2026) missed the target by far. Mirroring 10% of requests to a shadow slower than the mirror's timeout raised the primary's p99 by a median of 35%, and mirroring every request raised it by 96%. Each copy that timed out closed its HTTP/1.1 connection, and the next copy opened another.

Since 8 December each mirror has its own bounded set of connections to the shadow, and a copy that times out keeps its connection for the late answer (see [What changed](#what-changed)). Re-measured over 20 interleaved rounds on 8 December, the primary's p99 change against the same round's baseline had a median of −13% in both mirrored modes, with 95.9% confidence intervals of −39% to +1.5% at 10% and −36% to +8% at 100%. That host was too noisy to show 2%: the baseline's own p99 ranged from 214 to 994 µs.

On 12 December the same 20 rounds ran on a quieter host, where the baseline's p99 ranged only from 143 to 170 µs, and a real cost shows:

- **Slow shadow.** The median p99 change is +5.2% at 10% mirrored (interval −0.5% to +7.6%) and +2.4% at 100% (+1.0% to +6.4%). At 100% the interval excludes zero, and both intervals reach well past 2%.
- **A shadow that answers at once**, the control, now also 20 rounds: +6.1% at 10% (+2.2% to +10.7%) and +9.6% at 100% (+8.0% to +17.6%). Mirroring every request to a healthy shadow costs the primary about 10% of its p99 and 13.6 µs of proxy CPU per request.

So the week's target of at most 2% on the primary's p99 is not met. [What is left](#what-is-left) says where the cost goes and what #98 keeps to cut it.

Since 13 December, copies to an HTTP/1.1 shadow run on a thread of their own instead of the primaries' workers ([Copies off the workers](#copies-off-the-workers-13-december)). The host available that day was too noisy to show whether that helps: the baseline's p99 ranged from 166 to 511 µs, and an interleaved comparison of the builds before and after the change could not tell them apart. Sampling each proxy thread's CPU does show what the thread changed ([Refused before it is built, and where a copy's CPU goes](#refused-before-it-is-built-and-where-a-copys-cpu-goes-13-december)): with every request mirrored to a fast shadow, the workers used about 14 µs more per request than with no mirror before, and no more after. A copy the shadow has no connection for is now refused before anything of it is built. Since 14 December the copy path has a `perf` profile, and copies handed to the mirror's thread are gathered so it wakes once for a few of them, which cut its CPU per copy by 22% ([Profiled, and copies gathered](#profiled-and-copies-gathered-14-december)). On 15 December a profile with call graphs cut the workers' share of a copy by a quarter at 100% mirrored and by nearly two thirds at 10% ([The workers' share](#the-workers-share-15-december)). On 19 December the balancer's pick, which the workers make for every copy and every request, stopped allocating and stopped reading the time for endpoints never ejected, which cut the shadow's pick and lease on the workers by 30% ([The balancer's pick](#the-balancers-pick-19-december)). On 20 December the lease stopped taking a lock on the workers, and a host quiet enough to start the p99 runs re-measured both scenarios and the builds with and without the mirror's thread. It turned noisy during the runs, and no interval resolves 2% ([A lock-free lease, and the re-measurement](#a-lock-free-lease-and-the-re-measurement-20-december)). Later that day a second host stayed quiet through all three sets of 20 rounds, and they resolve: mirroring every request to a fast shadow costs the primary's p99 +12.5% (+4.4% to +18.4%), and the mirror's thread makes it worse, +10.9% (+6.8% to +20.0%) against the same build with copies on the workers ([A quiet host, and the mirror's thread judged](#a-quiet-host-and-the-mirrors-thread-judged-20-december)). On 21 December the thread was retired, and the copies run on the workers again ([The mirror's thread retired](#the-mirrors-thread-retired-21-december)). On 22 December a copy started writing its request and reading its answer in its own task, without hyper's client connection, which cut a copy's proxy CPU from 24.1 to 15.9 µs a request at 100% to a fast shadow, −9.1 µs paired by round (−12.3 to −3.3) ([A copy speaks its own HTTP/1.1](#a-copy-speaks-its-own-http11-22-december)). The host was too noisy for the p99. On 23 December the host was noisier still, so the p99 runs waited again, and a copy's CPU was taken apart instead ([Where a copy's CPU goes](#where-a-copys-cpu-goes-23-december)): of a whole copy's 17.8 µs on the sending thread, the proxy's own code is 2.4 µs, and about 10 µs is the kernel waking the shadow's thread, which loopback bills to the sender's CPU and a shadow on another host would not. On 24 December a host stayed quiet through 40 rounds of each scenario, and the copies' cost on the primary's p99 is now within the noise: every median change is between −2.7% and +1.5% and every interval contains zero, against +12.5% (+4.4% to +18.4%) at 100% to a fast shadow on 20 December. Three of the four intervals still reach +2.5% to +3.0%, so the target is not yet shown ([The copies within the noise](#the-copies-within-the-noise-24-december)). Since 25 December a script probes the host, runs more sets only while it stays quiet and pools them with those 40, but that day's host was too noisy for any ([Pooling sets while the host stays quiet](#pooling-sets-while-the-host-stays-quiet-25-december)). A second VM that day was quiet for two probes in fifteen, and turned noisy during the one set it started, so nothing new is pooled ([Two quiet probes in fifteen](#two-quiet-probes-in-fifteen-25-december-later)). On 26 December a third VM probed quiet twice in fourteen probes, and each time the script's own probe two minutes later was noisy, so no set ran ([Quiet for a probe at a time](#quiet-for-a-probe-at-a-time-26-december)). Later that day a fourth VM, as fast as 24 December's host, was quiet for 5 of 41 probes, and each time the script's own probe at once after was noisy again ([As fast as 24 December, not as steady](#as-fast-as-24-december-not-as-steady-26-december-later)). On 27 December a fifth VM stayed quiet through two pairs of sets, and pooled with 24 December's they make 80 rounds of each scenario: every interval still contains zero, and the upper bounds are +2.4% (slow shadow, 10%), +2.3% (slow, 100%), +0.4% (fast, 10%) and +3.0% (fast, 100%), so one of four is within +2% ([Eighty rounds each](#eighty-rounds-each-27-december)). On 28 December an eighth VM's fast set showed a cost at 100% mirrored, +9.0% (+5.1% to +13.1%). Across the hosts the change follows a copy's proxy CPU, so a copy has to cost less ([A cost shows at 100% to a fast shadow](#a-cost-shows-at-100-to-a-fast-shadow-28-december-later)).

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

## The workers' share (15 December)

The 15 December host (same 4-vCPU VM shape, rustc 1.97.0) was too noisy for the p99 runs. Six baseline runs gave a p99 from 278 to 462 µs, then six more from 242 to 385, against 143 to 170 on 12 December. Steal time was nil, so the noise is not another guest's CPU, but it is far over the 15% the target needs. So this host profiled the part of a copy the primaries' workers pay for, which needs no quiet host.

`perf` 6.8 recorded the proxy with frame-pointer call graphs: `-g -F 2999` for 10 s of a 15 s run at 5,000 requests a second, 50,000 requests, with both builds built with `CARGO_PROFILE_RELEASE_DEBUG=line-tables-only RUSTFLAGS="-C force-frame-pointers=yes"`. Each run was 10% or 100% mirrored to the fast shadow. [run.sh](data/mirroring/2026-12-15/workers/run.sh) ran four rounds. Each round ran both builds in both modes, and the builds swapped which went first each round. [summary.py](data/mirroring/2026-12-15/workers/summary.py) counts the workers' samples under `server::tee`. Those samples are everything a copy costs a worker: the sampling draw, `reserve` (the shadow's balancer pick and connection lease), building the copy's head and handing it to the mirror's thread. A sample there is 6.7 ns a request. The p99s these runs print do not count: the binaries carry debug info and `perf` is attached.

On the build before (3520076), with every request mirrored, the workers spent about 3.6 µs a request under `tee` ([summary](data/mirroring/2026-12-15/workers/summary.txt)):

- **`reserve`**, 1.2 µs: the balancer's pick for the shadow cluster and `ShadowConns::lease`.
- **Waking the mirror's thread**, 0.5 µs (`wake_by_val`): the eventfd write that wakes the thread's runtime. At 10% mirrored it cost the same 0.5 µs a request, half of the workers' whole share. A copy comes every 2 ms there, so after each 1 ms gather the queue was empty, and nearly every copy woke the thread.
- **The shadow host**, 0.4 µs: `shadow_host` copied the host, built the suffixed name with `format!` and copied that again into the `HeaderValue`.
- **Building a request that was then left out**, about 0.2 µs a request at 10%: `server::tee` parsed the target into a `Uri` (`Uri::from_shared`) and moved the headers into a `Request` and back for every request on a mirrored route, before the sampling draw. At 10%, nine requests in ten paid for that and were then left out.

Three changes cut those costs:

- **The draw comes first.** `Mirror::sample` draws and counts a request left out, and `Mirror::tee_sampled` mirrors one already drawn; `Mirror::tee` is the two together. `server::tee` asks `sample` before it parses or moves anything. `mirror::tests::sampling_first_then_teeing_is_the_same_as_teeing` checks that the same seed mirrors the same requests either way, with the same counts.
- **The shadow host is one allocation.** The suffixed name is built in one buffer from the borrowed host, and that buffer becomes the `HeaderValue` (and, for an HTTP/2 copy, the authority) without another copy. `mirror::tests::shadow_hosts_on_requests` covers ports, IPv6 literals, an empty Host, a Host that is not text, and HTTP/2 authorities with and without a Host.
- **The mirror's thread stays awake while copies come.** After a gather, it goes on gathering every `shadow::GATHER` (1 ms) until `shadow::STAY_AWAKE` (10 ms) passes with no copy, and only then sleeps. While it gathers, a copy handed over is only queued; a worker wakes the thread only when it has stopped. The thread clears its `awake` flag before it looks at the queue a last time, and a worker reads the flag after it queues, both sequentially consistent. So a copy queued by a worker that saw the flag set is found by that last look. A copy queued after the flag was cleared wakes the thread itself. Tests on runtimes of their own (`shadow::tests`): 120 copies 250 µs apart wake the thread once, and once more at most for each gap of 10 ms the test thread was held off the CPU for; after 10 ms with no copy, the thread sleeps, and the next copy wakes it and runs at once; 240 copies from four threads, with gaps from nothing to 15 ms, all run. The tests passed 30 times in a row with every CPU busy.

The same four interleaved rounds, the build before against both changes ([summary](data/mirroring/2026-12-15/workers/summary.txt), [runs](data/mirroring/2026-12-15/workers/runs.log)):

| build | mirrored | workers' samples under `tee`, per run | median (ns a request) | mirror thread's samples, per run |
|---|---:|---|---:|---|
| before | 10% | 175, 190, 178, 168 | 1,177 | 556, 716, 674, 653 |
| after | 10% | 55, 72, 73, 51 | 423 | 728, 750, 690, 600 |
| before | 100% | 494, 550, 523, 543 | 3,555 | 2,435, 2,696, 2,522, 3,026 |
| after | 100% | 423, 402, 394, 386 | 2,654 | 2,978, 2,607, 2,288, 2,573 |

Every run of the change spent less under `tee` than every run before it: −64% at 10% and −25% at 100%. The worker-side wake-up is gone from the profile. The mirror thread's own samples did not rise. Gathering every millisecond while copies come costs it no more than being woken for them did. An earlier pass with only the first two changes gave 1,227 to 944 ns at 10% and 3,801 to 3,138 ns at 100% ([summary](data/mirroring/2026-12-15/workers/summary-sampling-and-host.txt)). What the workers still pay at 100% is mostly `reserve`: the shadow cluster's balancer pick and the lease, about 1.2 µs a copy. The workers' total samples moved by up to 12% between runs of the same build, so the change in the whole proxy's CPU per request is not resolved here, and neither is the p99.

## The balancer's pick (19 December)

The 19 December host (same 4-vCPU VM shape, rustc 1.97.0) was too noisy for the p99 runs again. Two probes of six baseline runs gave a p99 from 228 to 326 µs and from 288 to 421 µs, against 143 to 170 µs on 12 December, with steal time at 0.3% ([probes](data/mirroring/2026-12-19/host/probes.txt), [scenario](data/mirroring/2026-12-19/host/probe.toml)). So this host took the other half of the task: what the workers still pay for a copy, mostly `reserve`.

The same `perf` setup as 15 December, on the build before (2b8a19b), split `reserve`'s samples: about half were `Balancer::pick` for the shadow cluster, and a third `ShadowConns::lease`. A pick over the shadow's one endpoint called `calloc` and `malloc` for its two per-level lists, read each endpoint's ejection against the time even when it had never been ejected, and on the bench stalled on store forwarding at every endpoint: `Census::add` wrote the level count as one byte and read it back as four for the next endpoint. Every primary request makes the same pick, on the same workers.

Three changes cut it:

- **No allocation up to 32 endpoints.** The pick's two lists, and the candidate list of a pick in panic, are `lb::Scratch`: on the stack for up to 32 entries, a `Vec` past that. `lb::tests::picks_are_the_same_either_side_of_the_inline_lists` checks clusters of 31, 32, 33 and 128 endpoints in two levels with a third of them down: picks land on exactly the available endpoints, about 93% on level 0 as the overprovisioning gives, retries fall through to the backups, and in panic every endpoint is picked.
- **`Census::levels` is a `u32`.** It is read and written once per endpoint, and a byte stored, then read back with its neighbours, cannot be forwarded from the store buffer.
- **A never-ejected endpoint skips the time.** `State::ejected` loads `ejected_until` first; zero, which is every endpoint never ejected or cleared, answers before `now` is turned into nanoseconds since the epoch. `endpoint::tests::never_ejected_is_never_ejected_at_any_time` checks instants before, at and long after the epoch, and after an ejection is cleared.

`benches/balancer.rs` has a new `cluster` group, a whole round-robin `Balancer::pick` over 1 to 1,000 endpoints in two levels ([steps](data/mirroring/2026-12-19/workers/pick-bench.txt)):

| endpoints | before | after | change |
|---:|---:|---:|---:|
| 1 | 125.9 ns | 102.2 ns | −19% |
| 10 | 219.6 ns | 143.2 ns | −35% |
| 100 | 1.158 µs | 719.3 ns | −38% |
| 1,000 | 11.03 µs | 5.92 µs | −46% |

On the proxy, four interleaved rounds of [run.sh](data/mirroring/2026-12-15/workers/run.sh), the build before against this one, counted the workers' samples ([summary.py](data/mirroring/2026-12-19/workers/summary.py), [summary](data/mirroring/2026-12-19/workers/summary.txt), [runs](data/mirroring/2026-12-19/workers/runs.log)). A sample is 6.7 ns a request:

| build | mirrored | under `tee` | under `reserve` | pick for the copy | the primaries' own pick | `tee` (ns a request) | `reserve` (ns a request) | primaries' pick (ns a request) |
|---|---:|---|---|---|---|---:|---:|---:|
| before | 10% | 62, 90, 95, 77 | 18, 26, 42, 17 | 7, 15, 21, 9 | 70, 102, 123, 84 | 557 | 147 | 620 |
| after | 10% | 72, 74, 60, 56 | 26, 17, 17, 20 | 7, 9, 5, 8 | 58, 52, 49, 35 | 440 | 123 | 337 |
| before | 100% | 423, 450, 475, 400 | 188, 188, 203, 161 | 70, 76, 99, 57 | 58, 56, 68, 53 | 2,911 | 1,254 | 380 |
| after | 100% | 417, 379, 380, 360 | 158, 123, 130, 133 | 49, 38, 45, 47 | 27, 45, 39, 32 | 2,531 | 877 | 237 |

At 100% mirrored, every run of the change spent less under `reserve` than every run before it, 1.25 to 0.88 µs a copy (−30%), and less in the copy's pick. The primaries' own picks fell in both modes with no overlap, by 38 to 46%, a saving every request gets, mirrored or not. The copy's whole share under `tee` fell from 2.91 to 2.53 µs at 100% (−13%), but one run of each build overlaps, so that is not resolved, and neither is the whole proxy's CPU per request: the workers' total samples moved by up to 28% between runs of the same build. What is left in `reserve` is mostly the lease: a lock, a hash of the endpoint's address and a clock read for the idle connection's age.

## The lease's hash (19 December)

A second run on 19 December, on a host as noisy as the first, took the next piece of `reserve`: `ShadowConns::lease`. Each lease, and each place given back, took the map's lock and hashed the endpoint's address with std's SipHash, and each lease also took a reference to the address for the map's `entry`, which a lease of an endpoint already in the map then dropped again.

- **The connection map hashes with FNV-1a**, written out in `shadow.rs`. The addresses come from the configuration and discovery, not from clients, so the map needs no defence against chosen collisions. `shadow::tests::the_address_hash_is_fnv_1a` checks FNV-1a's published values.
- **Only an endpoint's first lease adds its address to the map.** Later ones look it up and take no reference for it. `shadow::tests::each_endpoint_keeps_its_own_limit` holds 300 endpoints to two places each, finds an endpoint by an equal address in another allocation, and counts the references to each address: the map's one and each lease's.

`benches/shadow.rs` takes a place and gives it back on one thread, the endpoint alone in the map or among 100. That went from 99 ns to 80 ns either way (−19%; two runs of main and four of the change, one of whose 100-endpoint runs gave 102 ns, [steps](data/mirroring/2026-12-19/lease/bench.txt)).

On the proxy, the same four interleaved rounds of [run.sh](data/mirroring/2026-12-15/workers/run.sh), main (f854cd7) against the change ([summary.py](data/mirroring/2026-12-19/lease/summary.py), [summary](data/mirroring/2026-12-19/lease/summary.txt), [runs](data/mirroring/2026-12-19/lease/runs.log)), in ns a request:

| build | mirrored | under `tee` | `reserve` | `lease` |
|---|---:|---:|---:|---:|
| before | 10% | 453 | 137 | 57 |
| after | 10% | 353 | 123 | 37 |
| before | 100% | 2,544 | 950 | 370 |
| after | 100% | 2,497 | 870 | 323 |

The lease's median fell by 13% at 100% mirrored, but the runs of the two builds overlap (47 to 64 samples before, 45 to 53 after), so the change on the proxy is not resolved. What is left of the lease is the lock, which the mirror's thread also takes whenever a copy's connection goes back, and the reference counts a lease holds.

## A lock-free lease, and the re-measurement (20 December)

`ShadowConns::lease` took the connection map's mutex on the primary's worker, popped an idle connection, checked whether it had closed, and read the clock to see whether it had been idle too long. Giving a connection back took the same mutex on the mirror's thread. Now:

- **The worker takes no lock but the map's read lock.** Each endpoint's slots keep a `busy` count of leases held. A lease adds one with a compare-and-swap while the count is under `max_per_endpoint` and is refused otherwise. That is the same rule as before: with fewer leases busy than the limit, either a connection is idle or there is room to open one.
- **The copy takes its connection on the mirror's thread.** `Lease::send` pops the latest idle connection that is still open and was idle under 90 s, or opens one. A connection going back joins the idle list before its lease leaves `busy`, so a lease that finds room also finds the connection. The idle list's mutex is only taken on the mirror's thread, so the workers never wait on it. An endpoint never has more connections than leases in `busy`, because a lease opens one only when the idle list is empty.
- **A lease holds one reference.** The dial settings and counts live in an `Arc` that each endpoint's slots hold, so a lease clones only its slots, not the `ShadowConns` and the address.

`shadow::tests::connections_never_outnumber_the_limit_and_idle_ones_go_to_the_next_copy` has four threads lease and send 300 copies each over TCP to one endpoint with room for two connections. The shadow never sees a third connection, every copy after the first two rides an idle one, and a lease dropped before it sends leaves the idle connections as they were. `each_endpoint_keeps_its_own_limit` now also checks that a lease takes no reference to the address.

`benches/shadow.rs` gained a contended case: two threads take a place for the same endpoint and give it back, back to back, as two workers mirroring to one shadow do ([numbers](data/mirroring/2026-12-20/lease/bench.txt)):

| case | main (232c111) | this change |
|---|---:|---:|
| one thread, endpoint alone | 54.0 ns | 33.9 ns |
| one thread, among 100 | 54.4 ns | 32.8 ns |
| two threads, one endpoint | 1.33 µs | 572 ns |

The host probe at 03:08 UTC gave a baseline p99 of 164 to 185 µs over six runs, 13% apart, within the 15% the 12 December host held ([probes](data/mirroring/2026-12-20/host/probes.txt)). So both scenarios ran at once with 20 rounds each, then the interleaved comparison of the builds with and without the mirror's thread. The build without the thread is this change with `shadow::copies` returning `None`, as when the thread cannot start, so copies run on the workers ([wrapper](data/mirroring/2026-12-20/ab/edgefront-ab.sh), [scenario](data/mirroring/2026-12-20/ab/scenario.toml)). The host got noisier as the runs went on:

| scenario | mode | median p99 change | 95.9% interval | baseline p99 range (µs) |
|---|---|---:|---:|---:|
| slow shadow | 10% | +4.0% | −3.8% to +11.4% | 147 to 204 |
| slow shadow | 100% | +6.4% | −1.2% to +14.5% | |
| fast shadow | 10% | −6.6% | −14.6% to +21.5% | 142 to 350 |
| fast shadow | 100% | +9.9% | −2.2% to +39.8% | |

Paired by round, the build with the thread had a p99 +5.0% against the build without it (95.9% interval −5.8% to +14.2%), and was better in 8 of 20 rounds. Its proxy CPU per request was −1.5 µs (−4.2 to +4.2). Against the round's baseline, the build without the thread gave +7.2% and the build with it +15.0%, on a baseline of 154 to 362 µs. So on this host the thread shows neither a gain nor a cost, as on 13 December. It stays, because the CPU sampling of 13 December showed it takes the copies' work off the workers. The raw results are in [slow](data/mirroring/2026-12-20/slow), [fast](data/mirroring/2026-12-20/fast) and [ab](data/mirroring/2026-12-20/ab).

## A quiet host, and the mirror's thread judged (20 December)

A second VM of the same shape (4 vCPUs, rustc 1.97.0) probed noisy at 04:36 and 04:40 UTC (baseline p99 177 to 234 µs and 173 to 221 µs), then quiet at 06:00: 146 to 153 µs over six runs, 5% apart. So the three sets of 20 rounds ran back to back on release builds of main (d1559dd), the lock-free lease included, from 06:48 to 08:03 ([runs](data/mirroring/2026-12-20/quiet/runs.txt)). The baseline stayed close to 12 December's through them: its p99 ranged from 132 to 153 µs in the slow-shadow set (16% apart), 125 to 156 µs in the fast-shadow set and 125 to 165 µs in the comparison. A probe after the runs gave 127 to 193 µs, with one run at 193 and the rest from 127 to 150.

| scenario | mode | median p99 change | 95.9% interval | rounds better than the baseline | proxy CPU (µs per request) |
|---|---|---:|---:|---:|---:|
| slow shadow | no mirror | | | | 74.6 |
| slow shadow | 10% | +2.8% | +0.7% to +7.6% | 5 of 20 | 77.5 |
| slow shadow | 100% | +0.9% | −3.2% to +6.3% | 9 of 20 | 75.9 |
| fast shadow | no mirror | | | | 74.9 |
| fast shadow | 10% | +2.4% | −1.7% to +7.9% | 9 of 20 | 78.1 |
| fast shadow | 100% | +12.5% | +4.4% to +18.4% | 1 of 20 | 90.1 |

p50 moved by at most 4 µs. These are close to 12 December's (slow +5.2% and +2.4%, fast +6.1% and +9.6%): the cuts to the workers' share since then, a microsecond or two of a copy at 100%, did not move the p99. A copy to a fast shadow still costs the proxy 14.3 µs of CPU in all (paired by round, +10.0 to +16.9), on the same two CPUs as the primaries.

The comparison ran a baseline, then 100% to the fast shadow on main with copies on the workers (`shadow::copies` returning `None`, as when the thread cannot start) and on main as it is, in each of 20 rounds ([scenario](data/mirroring/2026-12-20/ab/scenario.toml), [wrapper](data/mirroring/2026-12-20/ab/edgefront-ab.sh)). [paired.py](data/mirroring/2026-12-20/quiet/paired.py) pairs them by round:

| build | median p99 change | 95.9% interval | rounds better | proxy CPU (µs per request) |
|---|---:|---:|---:|---:|
| copies on the workers, against the baseline | +4.8% | −2.8% to +11.5% | 7 of 20 | 87.6 |
| copies on the mirror's thread, against the baseline | +14.8% | +10.6% to +21.7% | 1 of 20 | 92.6 |
| the thread against the workers | +10.9% | +6.8% to +20.0% | 3 of 20 | +3.1 (−0.3 to +9.6) |

So on this proxy the mirror's thread costs the primaries' p99, by about 11%, rather than saving it. The thread takes the copies off the workers' queues, but with the proxy on two CPUs it is a third busy thread on the same two cores, so the likely reading is that a primary's worker now waits for the scheduler to give its core back, where before it waited behind a copy's few microseconds of tokio work. The build with the thread also used a median of 3.1 µs more CPU a request, which the runs do not resolve (−0.3 to +9.6). With the copies on the workers, the cost at 100% is +4.8%, and its interval still reaches +11.5%. The raw results are in [slow](data/mirroring/2026-12-20/quiet/slow), [fast](data/mirroring/2026-12-20/quiet/fast) and [ab](data/mirroring/2026-12-20/quiet/ab).

## The mirror's thread retired (21 December)

Copies to an HTTP/1.1 shadow run on the workers again, as a task of the runtime that teed the request, the way HTTP/2 copies always have. `shadow::copies`, the gather (`shadow::Copies`, `GATHER`, `GATHER_FLOOR`, `STAY_AWAKE`), the `mirror::Spawn` trait and `MirrorTarget::runtime` are gone. What the earlier changes cut on the workers stays: the sampling draw before anything is built, the refusal before a copy is built (`MirrorTarget::reserve`), the one-allocation shadow host, the allocation-free pick and the lock-free lease. The copy's task now takes the idle connection when it sends, on whichever worker runs it, so the idle list's mutex can be taken by two workers at once; it is held for a pop or a push.

`mirror::tests::a_copy_runs_on_the_runtime_that_teed_it` checks that the copy runs on the primaries' runtime, and the over-TCP tests that a slow or dead shadow never delays the primary pass unchanged.

The host this ran on was too noisy for the p99 runs: the probe ([probe](data/mirroring/2026-12-21/workers/probe.md)) gave a baseline p99 of 168 to 238 µs over six runs, 42% apart. Eight rounds of the baseline and of every request mirrored to the fast shadow ([scenario](data/mirroring/2026-12-21/workers/scenario.toml), [results](data/mirroring/2026-12-21/workers/mirroring.md)) gave a baseline p99 of 171 to 433 µs, and a copy +18.8 µs of proxy CPU a request (−1.5 to +24.0, paired by round), which neither resolves nor contradicts 20 December's 14.3 µs. The re-measurement waits for a quiet host.

## A copy speaks its own HTTP/1.1 (22 December)

Through hyper's client, each copy took two tasks: the copy's, and the connection's that hyper spawns, with a channel between them and a wake-up each way. The copy's task handed the request to the connection's task, which wrote it, read the answer and handed the head and then the body back. `shadow::wire` takes the connection's place. The copy's task writes the head and as much of the body as is ready in one write, then parses the answer from the connection's buffer as it arrives. A kept connection keeps its read and write buffers, so a copy on one allocates only the frames of the answer's body. What it speaks:

- **The request** is framed by its `Content-Length` or `Transfer-Encoding: chunked`, and chunked, with the header added, when it has a body and neither. Trailers go after the last chunk. A body longer or shorter than its length fails the copy, and so does a body that fails, with its own error, so the mirror now counts a primary that ends early as `aborted` over HTTP/1.1 too, where hyper's error hid the cause.
- **The answer** is parsed strictly: an `HTTP/1.0` or `HTTP/1.1` status line, token names, values without CR, LF or NUL, CRLF line ends, no folded lines, at most 100 fields and 64 KiB of head, the HTTP/1.1 client's default `max_response_header_bytes`. Interim answers are skipped, a 101 fails the copy, and HEAD, 204 and 304 have no body. A chunked body's size lines (at most 16 hex digits, extensions skipped) and trailer section are bounded too. The parser is the proxy's own: httparse, which hyper uses, would have been the workspace's 30th direct runtime dependency against a budget of 29.
- **The connection** is kept for the next copy only when the answer was read to its end, nothing followed it and neither side asked to close. A body read to the close, `Connection: close` and HTTP/1.0 without keep-alive close it. hyper's connection task noticed a shadow closing an idle connection at once; a copy now checks when it takes the connection, with one poll that reads only when the runtime has seen the socket become readable. A copy without a body that finds its kept connection closed after all, while writing or before the first byte of the answer, goes again on the next one, or a new one.

`shadow.rs`'s tests run each case over TCP against a scripted shadow (`answers_are_read_by_their_framing_on_one_kept_connection`, `an_answer_that_cannot_be_followed_closes_its_connection`, `bad_answers_fail_the_copy_and_free_its_place`, `a_body_goes_as_its_headers_frame_it`, `a_copy_without_a_body_goes_again_when_its_kept_connection_closed`), and `shadow::wire`'s unit tests table the parser and check by proptest that a chunked or sized body decodes the same however it is split. The over-TCP tests that a slow or dead shadow never delays the primary, and the TLS shadow test, pass unchanged.

**Cost.** `benches/shadow.rs` has a new `shadow_copy` group: whole copies over the loopback on a kept connection, from a current-thread runtime, timed by the sending thread's own CPU. Alternating builds of main and of this change for four rounds, a GET went from 19.6 to 21.4 µs to 17.0 to 18.4 µs, 12.8% less, and a POST with a 1 KiB body 15.0% less ([runs](data/mirroring/2026-12-22/runs.txt)). Each copy's thread now makes one `sendto`, one `epoll_wait` and one `recvfrom`, the fewest a request and its answer allow. The rest is the kernel's loopback TCP.

On the proxy, the host probed noisy at 04:50 UTC, with a baseline p99 of 221 to 273 µs, 24% apart ([probe](data/mirroring/2026-12-22/probe.md)). So instead of the 20-round p99 runs, 20 interleaved rounds compared the two builds' CPU ([scenario](data/mirroring/2026-12-22/ab/scenario.toml), [wrapper](data/mirroring/2026-12-22/ab/edgefront-ab.sh), [results](data/mirroring/2026-12-22/ab/mirroring.md)): each round ran a baseline, then every request mirrored to the fast shadow by main and by this change. That build still read heads with httparse; the shadow_copy runs compare main with the committed parser.

| mode, against the same round's baseline | proxy CPU (µs per request) | median p99 change | 95.9% interval |
|---|---:|---:|---:|
| copies through hyper's client (main, 0e8e285) | +24.1 (+16.8 to +29.1) | +0.9% | −6.6% to +10.7% |
| copies speaking their own HTTP/1.1 | +15.9 (+9.6 to +19.5) | −3.2% | −9.6% to +8.6% |
| the change against main | −9.1 (−12.3 to −3.3) | +3.3% | −12.8% to +13.7% |

The baseline's p99 ranged from 180 to 389 µs, so the p99 columns resolve nothing. The CPU does resolve: a copy costs the proxy about a third less. This host is slower than 20 December's, where main's copy cost 14.3 µs, so the absolute numbers are not comparable across hosts; the paired change is.

## Where a copy's CPU goes (23 December)

The host probed noisier than any before, with a baseline p99 of 262 to 1,146 µs and then 217 to 404 µs ([runs](data/mirroring/2026-12-23/runs.txt)), so the 20-round p99 runs were not started. With no `perf` on the host either, three measurements split a copy's CPU into the proxy's part and the kernel's:

- **Segments.** Around runs with and without every request mirrored to a fast shadow, `/proc/net/snmp` counts 2.01 to 2.02 TCP segments a copy: its request and its answer, each carrying the other side's ACK. Pure ACKs and delayed ACKs barely move. There is no extra segment to cut.
- **Context switches.** Sampling the proxy's threads, the workers sleep 3.92 times a request with no mirror and 4.08 times with every request mirrored, so a copy adds 0.16 sleeps. The answer to a copy mostly arrives while a worker is awake anyway, so saving the worker a wake-up is not where the cost is. The same samples put a copy at +17.0 µs of proxy CPU a request, paired by round over six rounds (+5.6 to +21.2).
- **The floor.** `benches/shadow.rs`'s `shadow_copy` group now also times the same request bytes written and the same answer read on a blocking socket, with no runtime and no parsing (`floor_get`, `floor_post_1k`). It also times that round trip against a shadow that spins on its socket instead of sleeping (`floor_get_busy_shadow`):

| case | sending thread's CPU per copy |
|---|---:|
| whole copy, GET (`get`) | 17.8 µs |
| whole copy, 1 KiB POST (`post_1k`) | 18.5 µs |
| same bytes, blocking socket (`floor_get`) | 15.4 µs |
| same bytes, 1 KiB POST (`floor_post_1k`) | 15.6 µs |
| same bytes, the shadow never sleeps (`floor_get_busy_shadow`) | 5.3 µs |

The proxy's own part of a copy is therefore 2.4 µs for a GET and 2.9 µs for a POST: the lease, the head, the parse and the task. The other 15.4 µs is the kernel's, and about 10 µs of it is waking the shadow's sleeping thread. On loopback, the sender's write runs the receiver's TCP receive and wakes its thread with an inter-processor interrupt, all on the sender's CPU, and on a VM that interrupt exits to the hypervisor. With every thread on one CPU, so that no interrupt is needed, a copy cost 3.8 µs and the floor 1.8 µs. A shadow on another host does that work on its own CPU: the proxy's write ends at its NIC.

This changes what is left to cut. The write and the read are already one system call each, and most of the kernel's part is work that this benchmark bills to the proxy only because the shadow shares its machine. The same is true of the primaries' own origin, which is why the baseline costs about 100 µs of proxy CPU a request on this host. A copy's cost on the primaries' p99 here is an upper bound on its cost against a remote shadow. Of what the proxy itself controls, 2.4 to 2.9 µs a copy is left.

The user and system split of the proxy's time in `/proc/<pid>/stat` was tried as a cheaper way to see the kernel's part, and dropped. The kernel derives it from tick samples and keeps both totals monotonic, so the system time of the same mode ranged from 16 to 64 µs a request.

## Still no quiet host (23 December, later)

The 20-round runs of both scenarios were to start on the first probe whose baseline p99 stayed within 15% across its six runs. Eighteen more probes of 37cab71, about eight minutes apart from 04:38 to 06:50 UTC on another VM of the same kind, never came close. The narrowest spread was 34% (301 to 405 µs) and the widest 204% (322 to 977 µs), with baselines about twice those of 20 December's quiet host ([probes](data/mirroring/2026-12-23/probes.txt)). So the p99 runs did not start that day.

## The copies within the noise (24 December)

The host, a 4-vCPU VM of the same kind (rustc 1.97.0), probed quiet at 04:38 UTC: a baseline p99 of 129 to 150 µs over six runs, 16% apart, after 121 to 146 µs a few minutes before. So both scenarios ran with 20 rounds each on a release build of main at 0ebfcff, whose proxy is 22 December's (`shadow::wire`). A probe between the sets gave 131 to 149 µs, so a second set of 20 rounds of each followed on the same host and build. A last probe gave 131 to 165 µs, 131 to 150 without one run. Inside the runs the baseline's p99 ranged from 118 to 180 µs, and from 118 to 170 without the first round of the first fast-shadow set ([runs](data/mirroring/2026-12-24/runs.txt)). [pooled.py](data/mirroring/2026-12-24/pooled.py) pairs every round with its own baseline and takes the two sets as one sample of 40:

| scenario | mode | median p99 change | interval (96.2%) | rounds better than the baseline | proxy CPU against the baseline (µs per request) |
|---|---|---:|---:|---:|---:|
| slow shadow | 10% | +1.5% | −0.8% to +3.0% | 16 of 40 | +0.7 (−0.9 to +1.5) |
| slow shadow | 100% | +0.1% | −3.1% to +2.5% | 19 of 40 | +0.2 (−0.9 to +1.9) |
| fast shadow | 10% | −2.7% | −5.1% to +0.4% | 26 of 40 | +1.1 (−0.4 to +2.5) |
| fast shadow | 100% | −0.3% | −3.2% to +2.5% | 21 of 40 | +11.5 (+10.8 to +12.0) |

The first set alone gave +1.4% (−2.9% to +3.8%) and −0.6% (−3.8% to +2.5%) with the slow shadow, and −3.5% (−6.9% to −0.4%) and +0.4% (−5.7% to +2.5%) with the fast one ([slow](data/mirroring/2026-12-24/slow), [fast](data/mirroring/2026-12-24/fast), [slow-2](data/mirroring/2026-12-24/slow-2), [fast-2](data/mirroring/2026-12-24/fast-2)). The median p50 moved by at most 2 µs.

On a host about as quiet as 20 December's second one, the cost that host showed is gone. Mirroring every request to a fast shadow then cost the primary's p99 +12.5% (+4.4% to +18.4%), and +4.8% (−2.8% to +11.5%) with the copies on the workers. Now it is −0.3% (−3.2% to +2.5%), with every interval containing zero and no median above +1.5%. A copy still costs the proxy 11.5 µs of CPU a request on this host, paired by round (14.3 on 20 December's, before `shadow::wire`), but the primaries' p99 no longer follows it. A slow shadow takes only 0.026 copies a request in both modes, because its 128 connections each hold a copy for the shadow's second, so its two modes measure the same load twice.

What is not shown yet is the target's bound. Three intervals reach +2.5% to +3.0%, above the +2% the target needs, and the fourth reaches +0.4%. With the medians this close to zero, that width is the benchmark's resolution at 40 rounds on this host rather than a cost: the baseline's own p99 has a standard deviation of 6% to 10% of its median across the rounds of a set. No cost showed past +2%, so the proxy's own 2.4 to 2.9 µs a copy was not cut, and the loopback wake-up was not set apart.

## Pooling sets while the host stays quiet (25 December)

Showing the bound now takes more 20-round sets on a host as quiet as 24 December's, pooled with that day's 40 rounds while the proxy is unchanged. Quiet hosts have been rare (three of the ten days with runs since 12 December), and the probes, the sets and the pooling were run by hand. So that any host that is quiet when a run starts can add rounds without that, `scripts/bench-mirroring-pooled.sh` does it:

```sh
OUT=docs/benchmarks/data/mirroring/2026-12-25 \
  POOL_WITH=docs/benchmarks/data/mirroring/2026-12-24 SINCE=0ebfcff \
  scripts/bench-mirroring-pooled.sh
```

- **Probes gate the sets.** It probes the host with [probe.toml](data/mirroring/2026-12-19/host/probe.toml) before the first set and after each scenario's set. It stops as soon as a probe's six p99s are more than 15% apart (`MAX_SPREAD`), judged by the new `edgefront-bench mirroring-quiet`.
- **Sets pool only with the same proxy.** With `POOL_WITH`, `SINCE` names the commit its sets were taken on. The script refuses to run if the proxy, its config crate, the binary or `Cargo.lock` differ from that commit, committed or not. Since 27 December `POOL_WITH` takes several directories, separated by spaces, so a run that adds sets without meeting the bound can be pooled by the next.
- **It stops at the bound.** After each pair of sets, the new `edgefront-bench mirroring-pool --bound 2` pools every set of each scenario, earlier ones included, and the script stops once every interval's upper bound is at most +2%, or after `MAX_SETS` pairs (3). The exit code says which: 0 for the bound met, 3 for a noisy host, 4 for sets that ran out.

`mirroring-pool` is pooled.py moved into the harness with tests. It pairs each round with its own set's baseline, refuses sets of two scenarios or a set without the baseline, and prints the median, the interval, the rounds better than the baseline and the proxy's CPU change. On 24 December's four sets it gives the published numbers to the tenth of a percent, and a unit test holds it to them.

The host that day was not quiet. Five probes from 02:56 to 04:15 UTC on another VM of the same kind put the baseline p99 at 700 to 2,429 µs, 39% to 160% apart within a probe, seven to ten times 24 December's. The runner's own probe, the fourth, stopped it before any set ([notes](data/mirroring/2026-12-25/notes.txt), [probes](data/mirroring/2026-12-25/probes.txt)). Nothing new is pooled, and the intervals are 24 December's.

## Two quiet probes in fifteen (25 December, later)

A fresh VM of the same kind ran the script on main at 77f9401, whose proxy is 0ebfcff's. From 04:38 to 05:49 UTC its twelve probes were all noisy, 25% to 390% apart within a probe, with baseline p99 from 171 to 1,271 µs. The probe at 05:55 was 11% apart (211 to 235 µs), and the script's own probe after it 10% (227 to 249 µs), so it started 20 rounds of the slow-shadow scenario.

The host did not stay quiet. Inside the set the baseline p99 ranged from 206 to 362 µs, 76% apart against 118 to 180 µs on 24 December, and the probe after it was 61% apart (184 to 296 µs), so the script stopped before the fast-shadow set. The set is kept in the data but not pooled. By itself it gives −4.1% at 10% (−10.5% to +1.8%) and −0.8% at 100% (−11.8% to +7.0%); pooled with 24 December's two slow sets it would give +0.5% (−2.9% to +2.3%) and +0.1% (−3.1% to +2.6%), still past +2% and no narrower than without it ([notes](data/mirroring/2026-12-25/second-vm/notes.txt), [probes](data/mirroring/2026-12-25/second-vm/probes.txt)).

So the intervals are still 24 December's. Of 20 probes on two VMs that day, two in a row were quiet, and they did not last the 36 minutes a set takes.

## Quiet for a probe at a time (26 December)

Another fresh VM of the same kind (rustc 1.100.1) ran the script on main at d5c4c79, whose proxy is still 0ebfcff's, with a loop that starts it, one pair of sets at most, whenever a probe is quiet. From 02:53 to 03:42 UTC it took fourteen probes. Two were quiet: 180 to 190 µs (5% apart) at 02:58 and 164 to 184 µs (13% apart) at 03:20. Each time the script's own first probe, started at once, was noisy, 36% and 35% apart, so it stopped before any set. The other ten were 24% to 240% apart ([notes](data/mirroring/2026-12-26/notes.txt), [probes](data/mirroring/2026-12-26/probes.txt)).

This host was not slow. Most noisy probes had five rounds at 165 to 195 µs, close to 24 December's 118 to 180 µs, and one or two rounds at 220 to 605 µs whose p99.9 was near 2 ms: short stalls rather than a slower host. A set's 20 rounds pair each mirrored run with its own round's baseline, but a stall in one run of a round still moves that round's change, so the probe's 15% limit stays. Nothing new is pooled, and the intervals are 24 December's.

## As fast as 24 December, not as steady (26 December, later)

A fourth fresh VM, the same 2.30 GHz Xeon as 24 December's host, ran the script on main at c086337, whose proxy is still 0ebfcff's, with the loop that starts it ([watch.sh](data/mirroring/2026-12-26/fourth-vm/watch.sh)), now with up to three pairs of sets. From 04:38 to 06:02 UTC it took 41 probes. Five were quiet, 12% to 15% apart, at 04:42, 04:51, 05:05, 05:10 and 05:14. Each time the script's own first probe, started at once, was noisy (17%, 63%, 195%, 23% and 173% apart), so it stopped before any set ([notes](data/mirroring/2026-12-26/fourth-vm/notes.txt), [probes](data/mirroring/2026-12-26/fourth-vm/watch.txt)).

This host was as fast as 24 December's: over all 246 rounds the baseline p99 was 127 to 394 µs, median 155 µs, nine in ten at or under 185 µs. It was less steady within a probe, mostly from one or two rounds stalled to 200 to 394 µs. 20 of the 41 probes were within 26%. For comparison, 24 December's own four probes were 14%, 16%, 21% and 26% apart, so three of them would not pass the script's 15%. The limit is the one #98's task sets, so it stays. Nothing new is pooled, and the intervals are 24 December's.

## Eighty rounds each (27 December)

A fifth fresh VM, the same 2.30 GHz Xeon as 24 December's host (rustc 1.100.1), ran the script on main at 6e6fa9d, whose proxy is still 0ebfcff's, with the loop that starts it on a quiet probe ([watch.sh](data/mirroring/2026-12-27/watch.sh), [notes](data/mirroring/2026-12-27/notes.txt)). This host was steadier than 26 December's: 14 of its 25 probes were quiet, and over their 150 baseline rounds the p99 was 134 to 226 µs, median 181 µs, a little slower than 24 December's 118 to 180 µs.

- **First pair (03:22 to 04:24 UTC).** Four runners stopped at their own first probe, 20% to 38% apart. The fifth started on a probe 10% apart, and its probes before, between and after the sets were 15%, 13% and 7% apart. It ran 20 rounds of the slow-shadow scenario (baseline p99 161 to 233 µs) and 20 of the fast one (140 to 230 µs). Pooled with 24 December's two sets, the bounds were +2.3%, +2.5%, +0.4% and +3.0% ([pooled slow](data/mirroring/2026-12-27/run-4/pooled-slow.md), [pooled fast](data/mirroring/2026-12-27/run-4/pooled-fast.md)). The runner went on to a second slow set that would have outlasted the loop's time limit, so it was stopped by hand as that set began and its empty output removed.
- **Second pair (04:37 to 05:40 UTC).** A second loop pooled 24 December's sets and the first pair through `POOL_WITH`, which now takes several directories. After two runners stopped at their first probe (23% apart each), the third started on a probe 12% apart and stayed quiet: 14%, 14% and 11%. It ran both scenarios again (slow 152 to 190 µs, fast 125 to 180 µs) and exited 4, the pair done without meeting every bound.

Pooled over 80 rounds of each scenario, four sets each ([pooled slow](data/mirroring/2026-12-27/second/run-2/pooled-slow.md), [pooled fast](data/mirroring/2026-12-27/second/run-2/pooled-fast.md)):

| mode | median p99 change | interval (96.7%) | better in | proxy CPU change (µs per request) | within +2% |
|---|---:|---:|---:|---:|---|
| slow shadow, 10% | +0.8% | −0.8% to +2.4% | 36 of 80 | +0.1 (−1.2 to +1.1) | no |
| slow shadow, 100% | +0.1% | −1.9% to +2.3% | 39 of 80 | +0.2 (−0.9 to +1.2) | no |
| fast shadow, 10% | −1.7% | −3.6% to +0.4% | 47 of 80 | +1.5 (+0.9 to +2.9) | yes |
| fast shadow, 100% | +1.4% | −2.1% to +3.0% | 38 of 80 | +13.1 (+11.6 to +13.7) | no |

Every interval still contains zero, and no median is past +1.4%. The slow intervals narrowed as rounds were added (+3.0% to +2.4% and +2.5% to +2.3% against 24 December's 40 rounds), but the fast 100% one widened from +2.5% to +3.0%. At 100%, today's two fast sets alone had medians of +1.8% (−6.3% to +7.6%) and +2.8% (−2.4% to +7.2%), against 24 December's −0.3% (−3.2% to +2.5%) for its two pooled, so the rounds added there leaned positive and spread wider. The copies cost the proxy 13.1 µs of CPU a request at 100% to a fast shadow, as before. Whether a cost of about 1% hides inside that interval is what the next sets decide: if it does, the bound cannot be shown by pooling and the proxy's own 2.4 to 2.9 µs a copy is what to cut.

## A sixth host, one slow set (27 December, later)

Over the same hours as the fifth VM's second pair, another fresh VM (Intel Xeon @ 2.10GHz, rustc 1.100.1) ran 26 December's loop on main at 6e6fa9d, whose proxy is still 0ebfcff's, pooling with 24 December's sets only, since it started before the 80 rounds landed ([watch.sh](data/mirroring/2026-12-27/sixth-vm/watch.sh), [notes](data/mirroring/2026-12-27/sixth-vm/notes.txt), [probes](data/mirroring/2026-12-27/sixth-vm/watch.txt)). From 04:36 to 05:58 UTC it took 22 probes, seven of them quiet. It was the fastest host yet: over the 132 probe rounds the baseline p99 was 105 to 306 µs, median 120 µs. Five times the script's own probe at once after a quiet one was noisy (31%, 31%, 167%, 66% and 18% apart). Once, at 04:57, it was quiet too (105 to 116 µs, 11% apart), so 20 rounds of the slow-shadow scenario ran, with the baseline p99 at 110 to 149 µs. The probe after the set was 63% apart (116 to 189 µs), so the script stopped before the fast-shadow set and pooled nothing.

The set is kept in the data but not pooled, since the script takes a set only with a quiet probe after it. By itself it gives +1.3% at 10% (−1.6% to +6.4%) and +2.6% at 100% (−3.3% to +7.7%). Pooled by hand with the four slow sets above, 100 rounds, it gives +1.0% (−0.6% to +2.4%) and +0.7% (−1.6% to +2.5%), against +0.8% (−0.8% to +2.4%) and +0.1% (−1.9% to +2.3%) without it ([pooled by hand](data/mirroring/2026-12-27/sixth-vm/unpooled-slow-100-rounds.md)). The slow medians have stayed between +0.1% and +1.5% through every pooling. If the real change is near +1%, the upper bound meets +2% only when the half-interval above the median narrows from about 1.4 to 1.0 points. If the interval narrows as 1/√n, that takes about twice the rounds, around 200 of each scenario. The published intervals stay the 80 rounds'.

## A seventh host, one slow set again (28 December)

Another fresh VM (Intel Xeon @ 2.10GHz, rustc 1.100.1) ran the loop on main at 82e55f2, whose proxy is still 0ebfcff's, with `POOL_WITH` holding the 80 published rounds ([watch.sh](data/mirroring/2026-12-28/watch.sh), [notes](data/mirroring/2026-12-28/notes.txt), [probes](data/mirroring/2026-12-28/watch.txt)). From 02:53 to 03:44 UTC it took 26 probes, four of them quiet. Over the 156 probe rounds the baseline p99 median was 153 µs, but most probes had one round stalled to 300 to 620 µs or drifted 140 to 220 µs within the probe. Twice the script's own probe at once after a quiet one was noisy (38% and 41% apart). Once, at 03:44, it was quiet too (134 to 149 µs, 11% apart), and 20 rounds of the slow-shadow scenario ran, with the baseline p99 at 133 to 209 µs. The probe after the set had one round stalled to 3,719 µs, so the script stopped before the fast-shadow set and pooled nothing, as on the sixth host.

By itself the set gives +4.8% at 10% (−0.6% to +12.9%) and +0.9% at 100% (−9.3% to +12.2%). Pooled by hand with the four published slow sets and the sixth host's, 120 rounds, it gives +1.4% (−0.3% to +2.8%) and +0.7% (−1.6% to +2.5%) ([pooled by hand](data/mirroring/2026-12-28/unpooled-slow-120-rounds.md)). The slow 10% median has now risen to +1.4% as rounds were added, and its upper bound moved away from +2%, not toward it. Neither by-hand pooling counts, since both sets ended on a noisy probe, so the published intervals stay the 80 rounds'.

## A cost shows at 100% to a fast shadow (28 December, later)

An eighth VM (Intel Xeon @ 2.10GHz, rustc 1.100.1) ran the loop twice on main at e51333a, whose proxy is still 0ebfcff's, with `POOL_WITH` holding the 80 published rounds ([notes](data/mirroring/2026-12-28/eighth-vm/notes.txt), probes in [the first loop](data/mirroring/2026-12-28/eighth-vm/watch.txt) and [the second](data/mirroring/2026-12-28/eighth-vm/second/watch.txt)). Six of its 14 probes were quiet. Twice the script's probe was quiet too:

- At 04:47 one slow-shadow set ran (baseline p99 119 to 176 µs), and the probe after it was 24% apart, so the script stopped.
- At 05:37 a slow-shadow set ran (128 to 218 µs), the probe after it was quiet (10% apart), and a fast-shadow set ran (128 to 221 µs). The probe after that was 20% apart, a drift from 160 to 192 µs rather than a stall, so the script stopped again and pooled nothing.

The second slow set has a quiet probe on each side, but the script pools only after a pair. Pooled by hand with the four published slow sets, 100 rounds, it gives +0.8% (−0.8% to +2.4%) at 10% and +0.1% (−1.9% to +2.0%) at 100% ([pooled by hand](data/mirroring/2026-12-28/eighth-vm/unpooled-slow-100-rounds.md)). All eight slow sets taken so far, 160 rounds, give +1.0% (−0.3% to +2.6%) and −0.2% (−1.9% to +1.7%) ([160 rounds](data/mirroring/2026-12-28/eighth-vm/unpooled-slow-160-rounds.md)). The slow shadow's cost at 100% is within +2%. At 10%, the median has stayed between +0.8% and +1.4%.

The fast set shows a cost. At 100% mirrored, the primary's p99 rose by a median of +9.0% (+5.1% to +13.1%), and only 1 round in 20 beat its baseline. A copy cost +15.9 µs of proxy CPU a request. At 10% the change was +1.7% (−3.5% to +4.1%). Pooled by hand with the four published fast sets, 100 rounds, 100% gives +2.6% (+0.1% to +4.7%), the first pooled interval that excludes zero ([pooled by hand](data/mirroring/2026-12-28/eighth-vm/unpooled-fast-100-rounds.md)). Across the five fast sets, the change at 100% follows what a copy costs in proxy CPU on each host:

| set | copy's proxy CPU (µs per request) | p99 change at 100% |
|---|---:|---:|
| 24 December, first | +11.3 | +0.4% (−5.7% to +2.5%) |
| 24 December, second | +11.6 | −0.3% (−3.3% to +3.0%) |
| 27 December, fifth VM, first | +14.8 | +1.8% (−6.3% to +7.6%) |
| 27 December, fifth VM, second | +14.8 | +2.8% (−2.4% to +7.2%) |
| 28 December, eighth VM | +15.9 | +9.0% (+5.1% to +13.1%) |

So the cost is real and is the copies' CPU on the proxy's two cores, as on 20 December. Hosts where a copy costs about 11 µs hide it, and hosts where it costs 15 to 16 µs show it. More pooled rounds will not reach +2% at 100% to a fast shadow. A copy has to cost less. Of the 17.8 µs a whole copy takes on the sending thread ([Where a copy's CPU goes](#where-a-copys-cpu-goes-23-december)), the proxy's own code is 2.4 µs. About 10 µs is waking the shadow's thread, which loopback bills to the proxy's CPU and a shadow on another host would not. The next step cuts the first and sets the second apart.

## The proxy's own part, cut and set apart (29 December)

The answer's head is now parsed in one pass. `shadow::wire` used to find the empty line, split the head into lines a second time, and fill an array of 100 header fields. `head_of` then searched that array three times, for `Connection`, `Transfer-Encoding` and `Content-Length`. Now each line is checked as it is found, and each field goes straight into the little a copy needs: whether `Connection` lists `close` or `keep-alive`, the last `Transfer-Encoding` value, and the one `Content-Length` with a flag when the values disagree. Token and text characters are looked up in tables instead of searched. A line that has ended and is broken fails at once, without waiting for the rest of the head. An idle connection is now stored with the time it expires, so the copy that reuses it compares two times and works out no duration.

Measured with callgrind, which counts instructions and so is not thrown off by a noisy host, on `benches/shadow.rs` built against main at c554e3e and against this change ([data](data/mirroring/2026-12-29/callgrind.txt), [how](data/mirroring/2026-12-29/notes.txt)):

| case | instructions per copy, before | after | change |
|---|---:|---:|---:|
| whole copy, GET (`get`) | 8,420 | 7,365 | −1,055 (−12.5%) |
| whole copy to a shadow that never sleeps (`get_busy_shadow`) | 8,419 | 7,367 | −1,052 (−12.5%) |

That is everything the sending thread does in user space for a copy: the copy, the runtime, and the bench building the request and reading the body. The answer's head was about 1,390 of those instructions (`parse_head` 1,061 and `head_of` 326) and is now about 370. The system calls are unchanged, as `strace` shows: one `sendto`, one `recvfrom` and one `epoll_wait` a copy.

The shadow's wake-up is now set apart in the bench. A new case, `get_busy_shadow`, sends whole copies to the shadow that spins instead of sleeping. So `get_busy_shadow` less `floor_get_busy_shadow` is the proxy's own part of a copy with no shadow wake-up on either side: the copy's code, the runtime, and the `epoll_wait` that a blocking socket does not need. Eight rounds alternated the two builds ([rounds](data/mirroring/2026-12-29/rounds.txt), [paired](data/mirroring/2026-12-29/paired.md)), on a 4-vCPU Xeon @ 2.10GHz:

| case | before | after | paired change (min to max) |
|---|---:|---:|---:|
| `get` | 18.56 µs | 18.20 µs | −0.33 µs (−2.05 to +1.20) |
| `get_busy_shadow` | 10.79 µs | 10.78 µs | −0.09 µs (−1.23 to +1.77) |
| `floor_get` | 15.45 µs | 15.39 µs | −0.04 µs (−0.79 to +2.01) |
| `floor_get_busy_shadow` | 7.72 µs | 7.44 µs | −0.23 µs (−0.93 to +2.09) |
| own part, sleeping shadow (`get` − `floor_get`) | 3.56 µs | 2.30 µs | −0.75 µs (−1.67 to +2.00) |
| own part, no shadow wake-up (`get_busy_shadow` − `floor_get_busy_shadow`) | 3.21 µs | 2.98 µs | −0.19 µs (−2.15 to +2.29) |

On this host the floor alone moved by up to 2 µs from round to round, so the times do not resolve a change of about 0.3 µs. The instruction counts do. With the wake-up set apart, the proxy's own part of a copy is about 3 µs on this host. Most of it is now the runtime's: its park, the `epoll_wait`, the timer wheel and the socket's readiness. The copy's own code is a small share of it. Against a sleeping shadow on the same host, a copy costs 18 µs. So most of what a copy costs the primaries on loopback is still the shadow's wake-up, billed to the proxy's CPU, which a shadow on another host would not cost.

## The first pooled run on the new proxy (29 December, later)

The one-pass answer head changed the proxy, so the 80 published rounds, taken on 0ebfcff's, no longer pool with new sets. A fresh VM (Intel Xeon @ 2.10GHz, rustc 1.100.1) ran the script on main at 89fb534 without `POOL_WITH`, from a loop that starts it on each quiet probe and lets each runner pool the sets of the runners before it ([watch.sh](data/mirroring/2026-12-29/pooled/watch.sh), [notes](data/mirroring/2026-12-29/pooled/notes.txt), [probes](data/mirroring/2026-12-29/pooled/watch.txt)). The loop renames a set whose probe after it was noisy to `unpooled-<set>`, so no runner pools it.

From 04:38 to 07:10 UTC it took 55 probes, 7 of them quiet. Over the 330 probe rounds the baseline p99 was 152 to 2,449 µs, median 188 µs, nine in ten at or under 241 µs, slower and less steady than 24 December's 118 to 180 µs. Five times the script's own probe at once after a quiet one was noisy (19% to 43% apart). Once, at 06:23, it was quiet too (166 to 182 µs, 9% apart), so 20 rounds of the slow-shadow scenario ran, with the baseline p99 at 169 to 291 µs. The probe after the set was 210% apart (202 to 626 µs), so the script stopped before the fast-shadow set.

By itself the set gives −6.7% at 10% (−11.6% to +2.9%) and −0.5% at 100% (−9.3% to +3.5%), with the copies' proxy CPU unchanged within the set's spread. It ended on a noisy probe, so it is kept as [run-5/unpooled-slow-1](data/mirroring/2026-12-29/pooled/run-5/unpooled-slow-1/mirroring.md) and not pooled. No fast-shadow set ran, so the 2% target is not shown on the new proxy, and the cost at 100% to a fast shadow is still unmeasured since the head was cut.

## A quiet fast set, a noisy probe after it (30 December)

A fresh VM (Intel Xeon @ 2.60GHz, rustc 1.100.1) ran the same loop on main at 8fef9ec, whose proxy is 89fb534's, from 02:54 to 04:54 UTC ([notes](data/mirroring/2026-12-30/pooled/notes.txt), [probes](data/mirroring/2026-12-30/pooled/watch.txt), [runs](data/mirroring/2026-12-30/pooled/watch-runs.txt)). The host was slower than 29 December's but steadier: over 138 probe rounds the baseline p99 was 207 to 330 µs, median 250 µs, with no stalled round, and 9 of 23 probes were quiet. Most noisy probes were one round off the other five, 16% to 34% apart.

Five runners started. Two stopped at their own first probe. Two ran a slow-shadow set each and ended on a probe 23% and 27% apart, so those sets are kept as `unpooled-slow-1`. The fifth, at 04:48, ran a slow set with a quiet probe on each side, the first set on this proxy that pools, and then a fast set. The probe after the fast set was 16% apart (249 to 288 µs), just over the 15% limit, so the fast set is kept as `unpooled-fast-1` and nothing is pooled with it.

| set | rounds | baseline p99 | 10% mirrored | 100% mirrored | copy's proxy CPU at 100% |
|---|---:|---:|---:|---:|---:|
| [run-4/slow-1](data/mirroring/2026-12-30/pooled/run-4/slow-1/mirroring.md) | 20 | 224 to 265 µs | −2.1% (−3.8% to +0.1%) | −0.8% (−4.8% to +0.4%) | −0.6 µs |
| [run-4/unpooled-fast-1](data/mirroring/2026-12-30/pooled/run-4/unpooled-fast-1/mirroring.md) | 20 | 215 to 295 µs | −1.4% (−7.6% to +0.9%) | −1.1% (−8.5% to +1.0%) | +15.3 µs |
| [run-2/unpooled-slow-1](data/mirroring/2026-12-30/pooled/run-2/unpooled-slow-1/mirroring.md) | 20 | 196 to 317 µs | −1.7% (−5.4% to +2.3%) | −1.0% (−3.3% to +3.3%) | −0.4 µs |
| [run-0/unpooled-slow-1](data/mirroring/2026-12-30/pooled/run-0/unpooled-slow-1/mirroring.md) | 20 | 239 to 324 µs | −1.7% (−4.4% to +1.0%) | +1.3% (−5.5% to +2.8%) | +0.5 µs |

By itself the fast set puts both upper bounds within +2%, with a copy costing +15.3 µs of proxy CPU at 100% mirrored. On 28 December a copy costing +15.9 µs on the eighth VM went with +9.0% (+5.1% to +13.1%), so this host does not repeat that cost, though one 20-round set that ended on a noisy probe cannot show the bound. Pooled by hand, all four slow sets on this proxy (today's three and 29 December's, 80 rounds) give −2.1% (−3.8% to −0.9%) at 10% and −0.4% (−1.8% to +1.0%) at 100%, both within +2%. Three of those sets ended on noisy probes, so the hand pooling only points the way. The script's rules still show nothing on this proxy.

## A second host the same day, two slow sets (30 December, later)

While that run went on, another fresh VM (Intel Xeon @ 2.10GHz, rustc 1.100.1) ran the same loop on main at 8fef9ec, from 04:37 to 07:35 UTC. It started before the run above published its pooled set, so it ran without `POOL_WITH` ([notes](data/mirroring/2026-12-30/second-vm/notes.txt), [probes](data/mirroring/2026-12-30/second-vm/watch.txt), [runs](data/mirroring/2026-12-30/second-vm/watch-runs.txt)). It took 50 probes, 12 of them quiet. Over the 300 probe rounds the baseline p99 was 166 to 646 µs, median 194 µs, nine in ten at or under 256 µs: faster than the first host that day but with stalls, like 29 December's.

Eight times the script's own probe at once after a quiet one was noisy (16% to 74% apart). Twice it was quiet too and a slow-shadow set ran, and both times the probe after the set was noisy, so the script stopped before the fast-shadow set and both sets are kept unpooled:

| set | rounds | baseline p99 | probe after | 10% mirrored | 100% mirrored |
|---|---:|---:|---:|---:|---:|
| [run-1/unpooled-slow-1](data/mirroring/2026-12-30/second-vm/run-1/unpooled-slow-1/mirroring.md) | 20 | 165 to 387 µs | 17% apart | +0.9% (−5.1% to +7.5%) | −5.4% (−7.6% to +1.9%) |
| [run-9/unpooled-slow-1](data/mirroring/2026-12-30/second-vm/run-9/unpooled-slow-1/mirroring.md) | 20 | 175 to 282 µs | 45% apart | +0.3% (−5.0% to +3.8%) | −0.0% (−4.2% to +6.2%) |

Pooled by hand, all six slow sets on this proxy (the first host's three, 29 December's and these two, 120 rounds) give −1.8% (−3.5% to −0.1%) at 10% and −0.7% (−2.7% to +0.5%) at 100%, both within +2% ([pooled by hand](data/mirroring/2026-12-30/second-vm/unpooled-slow-120-rounds.md)). Five of the six sets ended on noisy probes, so this only points the way. No fast-shadow set ran on this host, so the fast shadow at 100% still has only the one unpooled set above.

## Two quiet probes in forty-eight (31 December)

A fresh VM (Intel Xeon @ 2.30GHz, rustc 1.100.1) ran the loop again from 02:53 to 04:34 UTC, building 8fef9ec's code in a worktree so that its sets could pool with 30 December's one pooled set (`run-4/slow-1`). Main's proxy differs from 8fef9ec only in cluster membership, which a copy does not pass through, but the script refuses to pool across any change to `crates/edgefront-core/src`. The loop is [watch.sh](data/mirroring/2026-12-31/watch.sh), 29 December's with one change: `POOL_START` seeds the pool its runners start from ([notes](data/mirroring/2026-12-31/pooled/notes.txt), [probes](data/mirroring/2026-12-31/pooled/watch.txt), [runs](data/mirroring/2026-12-31/pooled/watch-runs.txt)).

It took 48 probes, and 2 were quiet. Over the 288 probe rounds the baseline p99 was 145 to 324 µs, median 229 µs, nine in ten at or under 279 µs. Most noisy probes had one or two rounds well off the rest (19% to 65% apart), so the host was not slow throughout, only unsteady. Both times a probe was quiet, the runner's own probe at once after was noisy (27% and 37% apart), so no set ran and nothing is added to the pool.

## The first pooled fast set, and a cost at 100% (1 January)

A fresh VM (Intel Xeon @ 2.30GHz, rustc 1.100.1) built 8fef9ec's code in a worktree again, so its sets could pool with 30 December's `run-4/slow-1`, and ran [31 December's loop](data/mirroring/2026-12-31/watch.sh) unchanged from 02:53 UTC ([notes](data/mirroring/2027-01-01/pooled/notes.txt), [probes](data/mirroring/2027-01-01/pooled/watch.txt), [runs](data/mirroring/2027-01-01/pooled/watch-runs.txt)). This host was the steadiest since 24 December: 8 of 12 probes were quiet. Over the 72 probe rounds the baseline p99 was 139 to 197 µs, median 167 µs, and the noisy probes were 16% to 21% apart. The session stopped the loop at its 2-hour limit ten minutes into a set that had written no rounds yet. While the host stayed quiet, a third runner was started by hand with the same pool.

- `run-0` ran one slow set and ended on a probe 16% apart, a drift up from 162 to 189 µs, so the set is kept as `unpooled-slow-1`.
- `run-1` ran a slow set and a fast set, each with a quiet probe on both sides: the first fast set on this proxy that pools.
- `run-2` ran a slow set that pools and a fast set that ended on a probe 21% apart, so it is kept as `unpooled-fast-1`.

Pooled by the script's rule ([slow](data/mirroring/2027-01-01/pooled/pooled-slow.md), [fast](data/mirroring/2027-01-01/pooled/pooled-fast.md)):

| mode | sets | rounds | median p99 change | interval | proxy CPU change (µs per request) |
|---|---:|---:|---:|---:|---:|
| slow shadow, 10% | 3 | 60 | +0.1% | −1.8% to +2.4% | +0.4 (−1.2 to +2.1) |
| slow shadow, 100% | 3 | 60 | +0.3% | −0.9% to +2.3% | +0.5 (−0.9 to +1.4) |
| fast shadow, 10% | 1 | 20 | +0.6% | −0.6% to +2.2% | +3.0 (+0.5 to +4.4) |
| fast shadow, 100% | 1 | 20 | +3.1% | +0.3% to +4.6% | +12.3 (+9.9 to +15.6) |

At 100% to a fast shadow the cost shows again: the interval is above zero, as on 28 December's eighth VM (+9.0% with a copy at 16 µs), and here a copy adds 12.3 µs of proxy CPU. By hand, not the script's result: today's two fast sets together give +2.6% (+0.7% to +4.6%) at 100%, and with 30 December's unpooled fast set +1.0% (−0.2% to +3.5%) over 60 rounds, a copy at +14.1 µs. All nine slow sets on this proxy, 180 rounds, give −0.9% (−1.8% to +1.0%) at 10% and +0.2% (−0.7% to +1.2%) at 100%. The slow shadow is within 2% by hand, and the pooled slow bounds are a few tenths above it. The fast shadow at 100% is not within 2%, and more rounds on quiet hosts are unlikely to change that while a copy costs 12 to 14 µs of proxy CPU on two cores.

## Pipelined copies, measured before they are gathered (2 January)

A copy one at a time pays for its own write, its own read and two wake-ups: the shadow's thread, which loopback bills to the sender's CPU, and the sender's own. Neither grows with the copy's size. So copies to one endpoint sent pipelined, several requests in one write on one connection with their answers read back in order, share those costs. HTTP/1.1 allows this (RFC 9112, section 9.3.2), and a copy's answer is read by nobody, so waiting for the answers ahead of it in line harms nothing.

`Lease::pipeline` sends a batch of copies this way (`shadow::Copies` gathers them: requests whose bodies are all here, encoded back to back in one buffer that is kept between batches). It reads each answer to the end of its body, keeps the connection when every answer was read and the last lets it be kept, and sends the batch again on a new connection when its kept one turned out to be closed. An answer that closes the connection, or is broken, leaves the copies after it unanswered. So a shadow that does not take pipelined requests answers the first copy of a batch and loses the rest, and the result says how many were answered and why the rest were not. The copies on the request path still go one at a time. Gathering them is the next task.

`benches/shadow.rs` has two new cases, both per copy, on a 4-vCPU Intel Xeon @ 2.80GHz ([data](data/mirroring/2027-01-02/shadow-copy.txt), two rounds). `get_pipelined/k` sends `k` whole GETs through `Lease::pipeline` from a current-thread runtime, against the same sleeping shadow as `get`. `floor_get_pipelined/k` writes the same `k` requests on a blocking socket:

| copies per write | whole copy (`get_pipelined`) | floor (`floor_get_pipelined`) |
|---:|---:|---:|
| 1 | 23.2 to 23.7 µs | 19.4 to 20.6 µs |
| 2 | 13.2 to 13.7 µs | 10.9 to 11.4 µs |
| 4 | 7.7 to 7.9 µs | 5.7 to 6.3 µs |
| 8 | 5.0 to 5.1 µs | 4.0 to 4.1 µs |
| 16 | 3.8 µs | 3.1 µs |

One copy at a time (`get`) took 24.0 to 24.5 µs on this host. Four copies per write cut a whole copy to a third of that, and eight to a fifth. The proxy's own part, the whole copy less the floor, falls from 3 to 4 µs at one copy per write to under 1 µs at sixteen. At 5,000 requests a second mirrored in full, as in the fast-shadow scenario, a copy comes every 200 µs. To share a write, copies to one endpoint have to wait for each other: up to about a millisecond gathers four or five of them. A copy's answer is read by nobody, so the wait delays no one.

## Copies gathered on the request path (2 January, later)

A route's `mirror` takes a `batch` (`max_batch`, 8 by default, at most 256; `window`, 1 ms by default, 1 to 100 ms and shorter than the mirror's timeout). With it, a copy with no body to an HTTP/1.1 shadow joins the open batch of the endpoint the shadow cluster's balancer picks. The copy is encoded straight from the primary's head into the batch's buffer, with the `-shadow` host written as it goes, so no header map is cloned and no request is built. The first copy of a batch takes a lease, or is refused when every connection to the endpoint is busy. The batch goes on that lease, its copies pipelined in one write, once it holds `max_batch` copies or its window ends, from one task a batch. The mirror's timeout runs from the batch's first copy, and the batch lingers for late answers as a lone copy does. `max_in_flight` still counts copies, so a full batch holds as many places as it has copies. A copy with a body still to come goes alone, as before, and `max_batch: 1` gathers nothing. The mirror counts `gathered` copies and `lost` ones, which went but were never answered because an answer ahead of them closed the connection. A shadow that does not take pipelined requests does that. The shadow's connections count `batches`.

`tests/mirroring.rs` serves gathered copies over TCP. 32 copies reach the shadow in 8 to 31 batches, each with its own request ID and the `-shadow` host, while a POST's copy goes alone with its body. A shadow that stalls, refuses connections or takes one request a connection never delays a primary, and costs the counts it should: refused copies once the stalled batch holds the only connection, failed copies, and one answered copy a batch with the rest lost.

`benches/shadow.rs` has a new group, `mirror_copy`. It tees GETs through a route's `Mirror` at 5,000 a second, every one mirrored, to the same sleeping shadow as `shadow_copy/get`, on one current-thread runtime. `alone` sends each copy on its own lease. `gathered_8_1ms` gathers them (at most 8, a 1 ms window). `none` tees the same requests with nothing mirrored. The time is the thread's CPU per request, so a copy's proxy CPU is `alone` or `gathered_8_1ms` less `none`. On a 4-vCPU Intel Xeon @ 2.30GHz, two rounds ([data](data/mirroring/2027-01-02/mirror-copy.txt)):

| | round 1 | round 2 |
|---|---:|---:|
| `none`, per request | 2.87 µs | 2.24 µs |
| `alone`, per request | 20.88 µs | 19.42 µs |
| `gathered_8_1ms`, per request | 7.10 µs | 6.57 µs |
| a copy alone | 18.0 µs | 17.2 µs |
| a copy gathered | 4.2 µs | 4.3 µs |

Gathering cut a copy's proxy CPU by about three quarters (−76%) in both rounds. The runtime's timers tick in milliseconds, so the requests came five to a tick, and the batches held 7.99 copies on average. A proxy at 5,000 requests a second spreads them over its workers, but the batch is the endpoint's, shared by the workers, so a 1 ms window still gathers about five copies. That is between the four and eight per write of the [pipelined measurement](#pipelined-copies-measured-before-they-are-gathered-2-january), 7.7 and 5.0 µs a whole copy there. Whether this brings the primary's p99 within 2% at 100% to a fast shadow is for the next pooled run, with `batch` on in the scenario's mirrored modes.

## What is left

The week's target is not met. Mirroring costs the primary's p99 a few percent with a slow shadow and about 10% with a shadow that takes every copy, and in both cases the cost follows the proxy CPU the copies add: 2.5 to 4.4 µs per request with a slow shadow, 13.6 µs with every request mirrored to a fast one. The proxy here runs on two CPUs, and copies are built, written and read on the same workers as the primaries, so a primary that becomes ready while a worker is busy with a copy waits for it. p50 stays where it was, which fits that reading, but no profile has confirmed it yet.

Copies to an HTTP/1.1 shadow have run on a thread of their own since 13 December, and sampling the threads shows their CPU left the workers, but no host quiet enough to show what that does to the p99 has measured it yet. A refused copy no longer builds anything. Since 14 December the copy path has a `perf` profile: two thirds of a copy is the kernel's `writev` and `recvfrom`, already the fewest calls HTTP/1.1 allows, and the user-space rest is spread thin over hyper's client and tokio. Gathering copies cut the mirror thread's CPU per copy by 22% (17.5 to 13.6 µs on that host) by waking the thread once for a few copies.

Since 15 December the workers' share of a copy is profiled and cut: the sampling draw comes before anything is built, the shadow host takes one allocation, and the mirror's thread stays awake while copies come, so the workers no longer wake it. That took the workers' time under `tee` from 1.18 to 0.42 µs a request at 10% mirrored and from 3.56 to 2.65 µs at 100%. Since 19 December the balancer's pick allocates nothing for up to 32 endpoints and reads no time for endpoints never ejected, which took the shadow's pick and lease on the workers from 1.25 to 0.88 µs a copy and the primaries' own picks from 0.38 to 0.24 µs a request. What is left on the workers is mostly the lease. A second change that day hashes the lease's addresses with FNV-1a and takes no reference to the address on a lease of a known endpoint: 99 to 80 ns a lease on one thread, and 370 to 323 ns a copy at 100% mirrored on the proxy, not resolved on that host. The lease's lock is what is left. Since 20 December the lease takes no lock on the workers but the map's read lock (54 to 34 ns on one thread, 1.33 µs to 572 ns with two threads on one endpoint). A host that probed quiet enough re-measured both scenarios, but it got noisier during the runs, and no interval resolves 2%. The interleaved comparison could not show whether the mirror's thread helps the p99. A second host that stayed quiet through 20 rounds of each set showed that it does not: with the thread, mirroring every request to a fast shadow costs the p99 +14.8%, and +4.8% with the copies on the workers, the thread +10.9% (+6.8% to +20.0%) against the workers paired by round. The cuts to the workers' share did not move the p99, which still follows the copies' total CPU: 14.3 µs a request at 100% to a fast shadow.

Since 21 December the thread is gone and the copies run on the workers again ([The mirror's thread retired](#the-mirrors-thread-retired-21-december)). Since 22 December a copy writes and reads its own HTTP/1.1 without hyper's connection task, and costs the proxy about a third less CPU: 15.9 against 24.1 µs a request at 100% to a fast shadow on that host, −9.1 µs paired (−12.3 to −3.3) ([A copy speaks its own HTTP/1.1](#a-copy-speaks-its-own-http11-22-december)). What is left of a copy is mostly the kernel's. Since 23 December that part is taken apart ([Where a copy's CPU goes](#where-a-copys-cpu-goes-23-december)). A copy adds two segments and 0.16 worker sleeps. Of a whole copy's 17.8 µs on the sending thread, the proxy's own code is 2.4 µs. About 10 µs is waking the shadow's thread, which loopback bills to the sender's CPU and a remote shadow would not.

Since 24 December a quiet host has re-measured both scenarios with 40 rounds each ([The copies within the noise](#the-copies-within-the-noise-24-december)). No cost shows: the median p99 change is between −2.7% and +1.5% in every mode, and every interval contains zero, against +12.5% (+4.4% to +18.4%) at 100% to a fast shadow on 20 December. Three intervals still reach +2.5% to +3.0%.

Since 25 December `scripts/bench-mirroring-pooled.sh` probes the host, runs sets of both scenarios only while it stays quiet, and pools them with 24 December's while the proxy is unchanged ([Pooling sets while the host stays quiet](#pooling-sets-while-the-host-stays-quiet-25-december)). That day's first host was too noisy for any set, and the second turned noisy during the one set it started. On 26 December a third host, and then a fourth as fast as 24 December's but with short stalls in most probes, were quiet for single probes only, and no set ran. 24 December's own probes would have passed the 15% limit once in four. On 27 December a fifth host stayed quiet through two pairs of sets: pooled over 80 rounds, fast 10% is within +2% and the other three bounds are +2.3% to +3.0%, every interval still containing zero ([Eighty rounds each](#eighty-rounds-each-27-december)). A sixth host that day ran one slow set but was noisy right after it, so the set is not pooled. Pooled by hand, it would leave the slow bounds at +2.4% and +2.5% ([A sixth host, one slow set](#a-sixth-host-one-slow-set-27-december-later)). On 28 December a seventh host did the same, and with both unpooled sets added by hand the slow bounds would be +2.8% and +2.5% ([A seventh host, one slow set again](#a-seventh-host-one-slow-set-again-28-december)). Later that day an eighth host ran a pair of sets, but the probe after the fast set was noisy, so nothing was pooled. Its fast set shows a cost at 100% mirrored, +9.0% (+5.1% to +13.1%), and pooled by hand over 100 rounds +2.6% (+0.1% to +4.7%). Across the hosts, the change follows the copy's proxy CPU: about 0% where a copy costs 11 µs, +9% where it costs 16 µs ([A cost shows at 100% to a fast shadow](#a-cost-shows-at-100-to-a-fast-shadow-28-december-later)).

Since 29 December the proxy's own part of a copy is cut and set apart ([The proxy's own part, cut and set apart](#the-proxys-own-part-cut-and-set-apart-29-december)). The answer's head is parsed in one pass, and a copy takes 12.5% fewer instructions on the sending thread (8,420 to 7,365). With the shadow's wake-up set apart, what is left of the proxy's part is about 3 µs, mostly the runtime's.

Later that day the first pooled run on the new proxy found no quiet host: 7 of 55 probes were quiet, one slow-shadow set ran and ended on a probe 210% apart, so nothing is pooled ([The first pooled run on the new proxy](#the-first-pooled-run-on-the-new-proxy-29-december-later)).

On 30 December a steadier host ran three slow sets and one fast set. Only one slow set had a quiet probe on each side. The fast set gives −1.1% (−8.5% to +1.0%) at 100% with a copy at +15.3 µs of proxy CPU, but the probe after it was 16% apart, so it is not pooled ([A quiet fast set, a noisy probe after it](#a-quiet-fast-set-a-noisy-probe-after-it-30-december)).

A second host that day, without that pooled set, ran two more slow sets, each ending on a noisy probe, and no fast set. Pooled by hand, the six slow sets on this proxy are within +2% at both shares (+0.5% at most); the fast shadow is what is left to show ([A second host the same day, two slow sets](#a-second-host-the-same-day-two-slow-sets-30-december-later)).

On 31 December a host running 8fef9ec's code, to pool with that set, was quiet for 2 probes in 48, and each time the next probe was noisy, so no set ran ([Two quiet probes in forty-eight](#two-quiet-probes-in-forty-eight-31-december)).

On 1 January a steadier host running 8fef9ec's code pooled two more slow sets and the first fast set on this proxy. Pooled over 60 rounds, the slow bounds are +2.4% and +2.3%. The fast set shows a cost at 100%, +3.1% (+0.3% to +4.6%), with a copy at +12.3 µs of proxy CPU ([The first pooled fast set, and a cost at 100%](#the-first-pooled-fast-set-and-a-cost-at-100-1-january)).

On 2 January a shadow's lease learned to send copies pipelined, several in one write, and `benches/shadow.rs` measured what that leaves of a copy: 24.0 to 24.5 µs one at a time, 7.7 to 7.9 µs a copy at four per write and 5.0 µs at eight ([Pipelined copies, measured before they are gathered](#pipelined-copies-measured-before-they-are-gathered-2-january)). Since more rounds did not bring the fast shadow at 100% within 2% while a copy costs 12 to 14 µs of proxy CPU, #98 now gathers the copies to each endpoint for a short window and sends them pipelined on the request path before the p99 is measured again. Later that day the request path started gathering them (`mirror.batch`): at 5,000 requests a second, all mirrored to a fast shadow, a copy's proxy CPU fell from 17.2 to 18.0 µs alone to 4.2 to 4.3 µs gathered, in batches of about eight ([Copies gathered on the request path](#copies-gathered-on-the-request-path-2-january-later)).

#98 keeps a task for the rest: turn `batch` on in the mirroring scenario's mirrored modes, then re-run `scripts/bench-mirroring-pooled.sh` on the new proxy, on a host as quiet as 24 December's, until every upper bound is at most +2%, pooling with the pooled sets of 30 December and 1 January (`POOL_WITH="docs/benchmarks/data/mirroring/2026-12-30/pooled/run-4 docs/benchmarks/data/mirroring/2027-01-01/pooled/run-1 docs/benchmarks/data/mirroring/2027-01-01/pooled/run-2" SINCE=8fef9ec`) only if the run builds 8fef9ec's proxy code. The fast shadow at 100% mirrored now shows a cost with an interval above zero, so the bound there may need a copy that costs the proxy less CPU rather than more rounds. Main has since changed `crates/edgefront-core/src` (cluster membership, off a copy's path), and the script refuses to pool across any change there, so a run on newer main starts without it. The loop in docs/benchmarks/data/mirroring/2026-12-29/pooled/watch.sh runs it on each quiet probe and pools the sets of one day's runners.
