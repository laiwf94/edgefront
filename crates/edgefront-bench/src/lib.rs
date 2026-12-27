//! edgefront-bench: the benchmark harness every track measures with.
//!
//! - [`load`]: the open-loop load generator. It sends on a fixed schedule
//!   of constant or stepped arrival rates over HTTP/1.1 or HTTP/2, and
//!   measures each request from the time it was due, so a stalled server
//!   cannot hide its stall by slowing the generator down (coordinated
//!   omission).
//! - [`histogram`]: the high dynamic range histogram each phase records
//!   its latencies in, three significant digits from a nanosecond to an
//!   hour.
//! - [`scenario`]: benchmark scenarios read from TOML under
//!   `bench/scenarios/`: the schedule, the object size mix, Zipf key
//!   popularity and a hit ratio target, turned into a schedule and a
//!   deterministic request source for [`load`].
//! - [`origin`]: the origin every target fetches from, serving the
//!   scenarios' objects with the same cacheable headers for all of them.
//! - [`targets`]: the competitor runner. Each target under
//!   `bench/targets/` is a pinned container image with its config; a run
//!   starts the origin, the target and the load generator on a private
//!   network, each on its own CPUs.
//! - [`measure`]: CPU sets, and the target's peak RSS, peak memory and CPU
//!   time read from its cgroup.
//! - [`report`]: the result of one scenario against one target as JSON,
//!   held to `bench/schema/result.schema.json` ([`schema`]), and the
//!   Markdown report made from many.
//! - [`tls`]: the TLS client a scenario with `[tls]` loads its target
//!   through.
//! - [`gate`]: the regression gate: repeated runs against the baseline
//!   commit's, judged metric by metric with a Mann-Whitney U test and a
//!   tolerance, and fixed size ceilings.
//! - [`limiter`]: limiter decisions per second at 1 to 16 threads, Rust
//!   against libpacer's `bench_limiter` (`scenarios/limiter_decisions.toml`).
//! - [`l4proxy`]: the L4 proxy's bulk throughput, round-trip latency and
//!   concurrent round trips, direct, through pacerd and through
//!   `edgefront limits` (`scenarios/l4_proxy.toml`).
//! - [`memory`]: memory per tracked client of libpacer's and
//!   edgefront-limiter's keyed tables.
//! - [`rls`]: Envoy's `ShouldRateLimit` calls for decision service
//!   scenarios (`scenarios/rls.toml`), and the probe that a rate limit
//!   service decides before it is loaded.
//! - [`resp`]: the Redis front end and Redis under `redis-benchmark`,
//!   pipelined (`scenarios/resp.toml`).
//! - [`diskread`]: a cache node's disk read throughput with every hit
//!   read from its disks, and the scaling from one disk to several
//!   (`bench/disk-read.sh`).
//! - [`cli`]: the `edgefront-bench` command line.

pub mod cli;
pub mod client;
pub mod diskread;
pub mod gate;
pub mod histogram;
pub mod httplimits;
pub mod l4proxy;
pub mod limiter;
pub mod load;
pub mod measure;
pub mod memory;
pub mod mirroring;
pub mod origin;
pub mod overload;
pub mod report;
pub mod resp;
pub mod rls;
pub mod scenario;
pub mod schema;
pub mod targets;
pub mod tls;
