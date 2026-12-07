#!/usr/bin/env bash
# Week 8 of the proxy track: the primary's p99 through edgefront proxy with
# and without mirroring to a slow shadow
# (crates/edgefront-bench/scenarios/mirroring.toml), release builds, the
# modes taking turns on a fresh proxy each run. The proxy runs on
# PROXY_CPUS and the harness (load generator, origin and shadow) on
# HARNESS_CPUS, so the two do not take each other's CPU; both default to
# halves of the machine. Writes $OUT/mirroring.md and $OUT/mirroring.json.
#
#   OUT=docs/benchmarks/data/mirroring scripts/bench-mirroring.sh
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=${OUT:-target/bench/mirroring}
SCENARIO=${SCENARIO:-crates/edgefront-bench/scenarios/mirroring.toml}
n=$(nproc)
half=$(( n / 2 > 0 ? n / 2 : 1 ))
PROXY_CPUS=${PROXY_CPUS:-0-$(( half - 1 ))}
HARNESS_CPUS=${HARNESS_CPUS:-$(( half < n ? half : 0 ))-$(( n - 1 ))}

cargo build --release --locked -q -p edgefront -p edgefront-bench
mkdir -p "$OUT"
taskset -c "$HARNESS_CPUS" target/release/edgefront-bench mirroring \
    --scenario "$SCENARIO" --edgefront target/release/edgefront \
    --proxy-cpus "$PROXY_CPUS" --json "$OUT/mirroring.json" | tee "$OUT/mirroring.md"
