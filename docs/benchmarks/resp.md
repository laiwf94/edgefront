# The Redis front end under redis-benchmark

Limiter week 11 (#109) set this target: `redis-benchmark` with pipelining reaches at least 2 million decisions a second on 16 cores with a p99 under 500 µs. This page is how that is measured, and the first numbers, from a 4-core host, which cannot show the 16-core target yet.

```sh
cargo build --release -p edgefront -p edgefront-bench
target/release/edgefront-bench resp --scenario crates/edgefront-bench/scenarios/resp.toml \
  --edgefront target/release/edgefront \
  --redis-server "$(command -v redis-server)" [--redis-cell libredis_cell.so] \
  --redis-benchmark "$(command -v redis-benchmark)" \
  --server-cpus 0-1 --client-cpus 2-3 --json results.json > report.md
```

## What runs

`edgefront-bench resp` (`crates/edgefront-bench/src/resp.rs`) loads each target on loopback with `redis-benchmark`, the load tool Redis ships:

- **edgefront**: `edgefront rls --redis 127.0.0.1:0`, the Redis front end (`edgefront_limiter::service::resp_server`) answering from the keyspace in the process.
- **Redis**: `redis-server` with persistence off and its default single command thread (`io-threads 1`), with redis-cell loaded when `--redis-cell` names the module, so it answers `CL.THROTTLE` too. Without the module its `CL.THROTTLE` runs are recorded as not answered.

The scenario (`crates/edgefront-bench/scenarios/resp.toml`) sends each command 2,000,000 times a run after 200,000 unmeasured, from 64 connections with 16 commands pipelined on each and 4 `redis-benchmark` threads. Every command names one of 100,000 keys (`__rand_int__`), so each server keeps a key per client:

- `CL.THROTTLE u:<n> 100000 100000 1`: redis-cell's GCRA decision, with a limit out of reach, so the cost measured is the decision;
- `INCR w:<n>`: a fixed window's counter, what an `INCR` and `EXPIRE` window sends for every request.

Before each measured run the harness sends the command once itself and fails the run on an error answer, since `redis-benchmark` would count one as a request. Each round starts every target fresh and the first target alternates between rounds. Throughput and latency are `redis-benchmark`'s own (`--csv`); with pipelining a command's latency runs from when its pipeline was sent to when its answer was read, so it includes waiting behind the other 1,023 commands in flight. The server's CPU seconds over the measured run and its peak resident memory come from `/proc`.

## 23 December 2026: 4 cores, without redis-cell

A 4-vCPU cloud VM (Intel Xeon @ 2.30 GHz, Linux 6.18, rustc 1.97.0, release build), the server on CPUs 0 and 1 and `redis-benchmark` on 2 and 3, five rounds. Redis is the host's Redis 7.0.15. Raw results: [data/resp/2026-12-23](data/resp/2026-12-23).

| target | command | commands/s | p50 | p99 | commands per CPU second | peak RSS |
|---|---|---:|---:|---:|---:|---:|
| edgefront | CL.THROTTLE | 1,331,558 | 0.663 ms | 1.735 ms | 738,007 | 18.9 MiB |
| edgefront | INCR | 1,598,721 | 0.543 ms | 1.079 ms | 900,901 | 20.2 MiB |
| Redis 7.0.15 | INCR | 887,705 | 1.055 ms | 1.591 ms | 934,579 | 19.5 MiB |

Medians of five rounds. `redis-benchmark` times a run in whole milliseconds, so throughput comes in steps (1,331,558 is 2,000,000 in 1.502 s).

- On two CPUs, edgefront answers 1.8 times Redis's `INCR` throughput, because it uses both and Redis's commands run on one thread; per CPU second the two are within 4%.
- edgefront's `CL.THROTTLE` costs about a fifth more CPU than its `INCR` (738,007 against 900,901 commands per CPU second).
- No p99 here is under 500 µs. With 1,024 commands in flight on two server CPUs, a command waits for those ahead of it; the target is for 16 cores, where the server has eight.

## 25 December 2026: 4 cores in CI, with redis-cell

The bench workflow's `resp` job (`.github/workflows/bench.yml`) now runs the scenario on every push to main that touches the code, against Redis with redis-cell: its v0.4.0 release for x86_64 Linux, downloaded and checked against the tarball's SHA-256 (`f86380f6…2c036c06`) before Redis loads it. The job fails unless both targets answer both commands in all five rounds. This is its first run, [51737309162](https://github.com/laiwf94/edgefront/actions/runs/51737309162): a GitHub-hosted runner with 4 vCPUs (AMD EPYC 9V45), the server on CPUs 0 and 1 and `redis-benchmark` on 2 and 3, the runner's Redis 8.0.5. The report is in [data/resp/2026-12-25-ci](data/resp/2026-12-25-ci), and `results.json` is in the run's `bench-resp` artifact.

| target | command | commands/s | p50 | p99 | commands per CPU second | peak RSS |
|---|---|---:|---:|---:|---:|---:|
| edgefront | CL.THROTTLE | 1,596,169 | 0.495 ms | 3.135 ms | 913,242 | 19.1 MiB |
| edgefront | INCR | 1,996,008 | 0.447 ms | 1.015 ms | 1,098,901 | 19.6 MiB |
| Redis 8.0.5 + redis-cell | CL.THROTTLE | 347,102 | 2.255 ms | 22.543 ms | 359,066 | 23.7 MiB |
| Redis 8.0.5 + redis-cell | INCR | 998,502 | 0.815 ms | 1.503 ms | 1,052,632 | 25.0 MiB |

Medians of five rounds.

- **`CL.THROTTLE`.** edgefront answers 4.6 times as many as Redis with redis-cell, with a p99 a seventh of Redis's (3.1 ms against 22.5 ms). Per CPU second it does 2.5 times the work, so most of the gap is the cost of the decision, not edgefront's second CPU. redis-cell's GCRA calls back into Redis through the module API to read and write its key on every decision.
- **`INCR`.** edgefront answers twice Redis's throughput on two CPUs, and per CPU second the two are within 5%. That matches 23 December.
- **edgefront's `CL.THROTTLE` p99 is uneven.** Rounds 1 to 3 are 3.1 to 3.2 ms and rounds 4 and 5 are 1.2 to 1.4 ms, while its p50 stays between 0.43 and 0.54 ms. A shared runner's neighbours are a likely cause, but this run cannot tell. The 16-core run below will show whether the tail holds with eight server CPUs.
- **Memory.** edgefront peaks at 19 MiB, Redis with redis-cell at 24 to 25 MiB, both holding 100,000 keys.
- **The first round is slower.** edgefront's round 1 is 1.33 million for both commands, against 1.59 to 2.0 million after it. The first measured run on a fresh runner is slower; the median leaves it out.

## What is left

- **16 cores.** The 2 million a second and 500 µs target needs a 16-core host, the server on eight CPUs and `redis-benchmark` on the other eight. GitHub's standard runners have four, and the hosts these benchmarks have run on so far have had four too. The next task on #109 is that run: `edgefront-bench resp` with `--server-cpus 0-7 --client-cpus 8-15`, redis-cell as pinned in CI.
