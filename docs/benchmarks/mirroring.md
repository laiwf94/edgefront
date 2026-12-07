# What mirroring to a slow shadow costs the primary

Proxy week 8 (#98) set this target: mirrored requests never affect the primary response, or its p99, by more than 2%. The tests already show the first half. A slow or dead shadow never holds up a primary (`crates/edgefront-proxy/tests/mirroring.rs`, `crates/edgefront/tests/e2e_routing.rs`). This page measures the second half on a release build under fixed-rate load. **The target is not met.** Mirroring 10% of requests to a shadow slower than the mirror's timeout raised the primary's p99 by a median of 35%. Mirroring every request raised it by 96%. The cost comes from the copies that time out, not from copying itself. With a shadow that answers at once, a copy costs a sixth of the CPU and almost no memory.

Measured on a 4-vCPU cloud VM (Intel Xeon @ 2.30 GHz, Linux 6.18, rustc 1.97.0, release build) on 7 December 2026, with nothing else running. Raw results: [data/mirroring](data/mirroring).

```sh
OUT=docs/benchmarks/data/mirroring scripts/bench-mirroring.sh
SCENARIO=crates/edgefront-bench/scenarios/mirroring_fast_shadow.toml \
  OUT=docs/benchmarks/data/mirroring/fast-shadow scripts/bench-mirroring.sh
```

## What runs

`edgefront-bench mirroring` (`crates/edgefront-bench/src/mirroring.rs`) starts `edgefront proxy` in front of two servers:

- a primary origin that answers `GET /obj/1024/mirrored` with 1 KiB at once;
- a shadow that counts each copy as it arrives, then answers 500 after `shadow_delay_ms`.

The proxy runs on CPUs 0 and 1 (`taskset`), and the harness runs on CPUs 2 and 3. The harness is the load generator, the origin and the shadow. Each mode is one configuration of the same route; everything else is the same. The first mode has no mirror and is the baseline. The others mirror 10% or 100% of requests with a 250 ms timeout and `max_in_flight` 4,096.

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

`crates/edgefront/tests/bench_mirroring.rs` runs a short version against the test build in CI. It checks that every mode answers every request and that each mirrored mode sends the shadow its share of copies.

## A slow shadow: 8 runs of each mode

The shadow holds each copy for 1 s, four times the mirror's timeout, so every copy times out (`scenarios/mirroring.toml`). Medians of the 8 runs:

| mode | p50 (µs) | p99 (µs) | p99.9 (µs) | proxy CPU (µs per request) | proxy peak RSS (MiB) |
|---|---:|---:|---:|---:|---:|
| no mirror | 106 | 201 | 2,374 | 74.2 | 16.0 |
| slow shadow, 10% | 117 | 277 | 2,976 | 99.1 | 23.3 |
| slow shadow, 100% | 156 | 435 | 3,072 | 198.9 | 76.4 |

Each mirrored run's p99 against the baseline run in the same round:

| mode | median change | lowest | highest | rounds worse than the baseline |
|---|---:|---:|---:|---:|
| slow shadow, 10% | +35.1% | +6.7% | +223.1% | 8 of 8 |
| slow shadow, 100% | +95.8% | +8.6% | +406.4% | 8 of 8 |

On this host the baseline's own p99 ranged from 134 to 271 µs across the 8 rounds. One round cannot resolve a change of a few percent, but this one is far larger than that. Every mirrored run was slower than its round's baseline. That has a chance of 1 in 256 per mode if mirroring made no difference. The p50 rose too, by 10% and 47%.

Every run answered all 150,000 requests with a 2xx. The shadow received 0.099 to 0.101 copies per request at 10% and 1.000 at 100%.

## The control: a shadow that answers at once

The same load and modes, but the shadow answers 500 at once, so no copy times out (`scenarios/mirroring_fast_shadow.toml`). This was 2 runs of each mode, 15 s measured:

| mode | p50 (µs) | p99 (µs) | proxy CPU (µs per request) | proxy peak RSS (MiB) |
|---|---:|---:|---:|---:|
| no mirror | 108 | 191 | 78.9 | 16.3 |
| fast shadow, 10% | 114 | 292 | 83.7 | 17.2 |
| fast shadow, 100% | 106 | 185 | 100.0 | 20.0 |

What each copy costs the proxy:

| shadow | sample | CPU per copy (µs) | memory per copy in flight |
|---|---:|---:|---|
| answers at once | 100% | about 21 | 3.7 MiB more RSS |
| slow | 100% | about 125 | 60 MiB more RSS, for about 1,250 copies waiting at once (about 49 KiB each) |
| slow | 10% | about 250 | 7 MiB more RSS |

Two runs are too few to read a p99 from: the 10% mode's p99 here, +53%, is within this host's run-to-run spread. The CPU and memory numbers, though, are steady from run to run.

## Why, and what is next

A copy that times out drops its request on the shadow connection. HTTP/1.1 cannot cancel one request and keep the connection, so the connection is closed, and the next copy opens a new one. A slow shadow therefore costs a TCP connect and a close for every copy. It also keeps a task, a connection and its buffers alive for each copy until its timeout. That work shares the proxy's two worker threads with the primaries, so it shows up as queueing in the primary's tail.

#98 keeps a task to bring the slow-shadow case under 2%. The task has two parts:

- **Cut what a timed-out copy costs.** Options include:
  - copies to an HTTP/2 shadow cancel a stream instead of closing a connection;
  - an HTTP/1.1 shadow gets a pool of its own, bounded so that copies the shadow cannot take are refused early instead of each opening a connection;
  - copies run below the primaries' priority.
- **Measure tightly enough to resolve 2%.** That means more and longer runs, judged with a confidence interval on the paired change, on a quieter host than this one.
