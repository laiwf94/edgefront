#!/usr/bin/env bash
# Week 8 of the proxy track: show mirroring's 2% bound on the primary's p99
# by pooling 20-round sets of both mirroring scenarios, run only while the
# host is quiet. It probes the host (PROBE: six baseline runs) before the
# first set and after each scenario's set, and stops as soon as a probe's
# p99s are more than MAX_SPREAD percent apart. After each pair of sets it
# pools every set of each scenario, those in POOL_WITH included, with
# `edgefront-bench mirroring-pool`, and stops once every interval's upper
# bound is at most BOUND percent, or after MAX_SETS pairs.
#
# Earlier sets pool only with sets of the same proxy: with POOL_WITH, SINCE
# names the commit they were taken on, and the script refuses to run if the
# proxy's code differs from it (committed or not). POOL_WITH takes several
# directories separated by spaces, so a run that added sets without meeting
# the bound can be pooled by the next one.
#
#   OUT=docs/benchmarks/data/mirroring/2026-12-25 \
#   POOL_WITH=docs/benchmarks/data/mirroring/2026-12-24 SINCE=0ebfcff \
#   scripts/bench-mirroring-pooled.sh
#
#   POOL_WITH="docs/benchmarks/data/mirroring/2026-12-24 \
#     docs/benchmarks/data/mirroring/2026-12-27/run-4" ...
#
# Exit codes: 0 when every bound is met, 3 when the host was noisy, 4 when
# MAX_SETS pairs ran without meeting every bound, 1 or 2 on errors.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=${OUT:-target/bench/mirroring-pooled}
BOUND=${BOUND:-2}
MAX_SPREAD=${MAX_SPREAD:-15}
MAX_SETS=${MAX_SETS:-3}
PROBE=${PROBE:-docs/benchmarks/data/mirroring/2026-12-19/host/probe.toml}
SLOW=${SLOW:-crates/edgefront-bench/scenarios/mirroring.toml}
FAST=${FAST:-crates/edgefront-bench/scenarios/mirroring_fast_shadow.toml}
read -r -a POOL_DIRS <<< "${POOL_WITH:-}"
SINCE=${SINCE:-}
n=$(nproc)
half=$(( n / 2 > 0 ? n / 2 : 1 ))
PROXY_CPUS=${PROXY_CPUS:-0-$(( half - 1 ))}
HARNESS_CPUS=${HARNESS_CPUS:-$(( half < n ? half : 0 ))-$(( n - 1 ))}

# The code a copy runs through: the proxy, its config and the binary.
PROXY_PATHS=(crates/edgefront-proxy/src crates/edgefront-core/src crates/edgefront/src Cargo.lock)
for dir in ${POOL_DIRS[@]+"${POOL_DIRS[@]}"}; do
    if [ ! -d "$dir" ]; then
        echo "POOL_WITH names $dir, which is not a directory" >&2
        exit 2
    fi
done
if [ ${#POOL_DIRS[@]} -gt 0 ]; then
    if [ -z "$SINCE" ]; then
        echo "POOL_WITH needs SINCE, the commit its sets were taken on" >&2
        exit 2
    fi
    if ! git diff --quiet "$SINCE" -- "${PROXY_PATHS[@]}"; then
        echo "the proxy differs from $SINCE, so the sets in ${POOL_DIRS[*]} cannot be pooled:" >&2
        git diff --stat "$SINCE" -- "${PROXY_PATHS[@]}" >&2
        exit 2
    fi
fi

cargo build --release --locked -q -p edgefront -p edgefront-bench
bench=target/release/edgefront-bench
mkdir -p "$OUT"
echo "$(date -u +%FT%TZ) $(git rev-parse --short HEAD) proxy $PROXY_CPUS, harness $HARNESS_CPUS" >> "$OUT/runs.txt"

run() { # SCENARIO DIR
    mkdir -p "$2"
    echo "$(date -u +%H:%M) $2: $1" >> "$OUT/runs.txt"
    taskset -c "$HARNESS_CPUS" "$bench" mirroring --scenario "$1" \
        --edgefront target/release/edgefront --proxy-cpus "$PROXY_CPUS" \
        --json "$2/mirroring.json" > "$2/mirroring.md"
}

probes=0
probe() {
    probes=$(( probes + 1 ))
    local name="$OUT/probe-$probes"
    run "$PROBE" "$name"
    if ! "$bench" mirroring-quiet --max-spread "$MAX_SPREAD" "$name/mirroring.json" | tee -a "$OUT/probes.txt"; then
        echo "$(date -u +%H:%M) stopped: the host is noisy" | tee -a "$OUT/runs.txt"
        exit 3
    fi
}

pooled() { # KIND: slow or fast
    local sets=() dirs=() pool
    for pool in ${POOL_DIRS[@]+"${POOL_DIRS[@]}"}; do dirs+=("$pool/$1" "$pool/$1"-*); done
    for dir in ${dirs[@]+"${dirs[@]}"} "$OUT/$1"-*; do
        if [ -f "$dir/mirroring.json" ]; then sets+=("$dir/mirroring.json"); fi
    done
    "$bench" mirroring-pool --bound "$BOUND" --json "$OUT/pooled-$1.json" "${sets[@]}" \
        | tee "$OUT/pooled-$1.md"
}

probe
for (( set = 1; set <= MAX_SETS; set++ )); do
    run "$SLOW" "$OUT/slow-$set"
    probe
    run "$FAST" "$OUT/fast-$set"
    probe
    met=yes
    pooled slow || met=no
    pooled fast || met=no
    if [ "$met" = yes ]; then
        echo "$(date -u +%H:%M) every upper bound is within +$BOUND%" | tee -a "$OUT/runs.txt"
        exit 0
    fi
done
echo "$(date -u +%H:%M) stopped after $MAX_SETS sets: a bound is still past +$BOUND%" | tee -a "$OUT/runs.txt"
exit 4
