#!/usr/bin/env bash
# Probe the host for MINUTES (150); on a quiet probe start
# scripts/bench-mirroring-pooled.sh (MAX_SETS pairs) as run-N, without the
# sets taken on 0ebfcff's proxy, since 89fb534's differs. Each runner pools
# the earlier runners' sets of this loop (same proxy, SINCE), so pairs that
# finished on a quiet probe count even when a later probe stopped a runner.
# A set whose probe after it was noisy is renamed unpooled-<set>, so no
# runner pools it.
# Used on 29 December (#98). On 31 December POOL_START seeded the pool
# with sets taken earlier on the same proxy (SINCE).
set -u
cd "$(git rev-parse --show-toplevel)"
OUT=${WATCH_OUT:-docs/benchmarks/data/mirroring/2026-12-29/pooled}
SINCE=${SINCE:-$(git rev-parse --short HEAD)}
PROBE=docs/benchmarks/data/mirroring/2026-12-19/host/probe.toml
bench=target/release/edgefront-bench
mkdir -p "$OUT"
end=$(( $(date +%s) + ${MINUTES:-150} * 60 ))
i=0; r=0; pool="${POOL_START:-}"
while [ "$(date +%s)" -lt "$end" ]; do
  i=$((i+1)); d="$OUT/watch-$i"; mkdir -p "$d"
  taskset -c 2-3 "$bench" mirroring --scenario "$PROBE" --edgefront target/release/edgefront --proxy-cpus 0-1 --json "$d/mirroring.json" > "$d/mirroring.md"
  if "$bench" mirroring-quiet --max-spread 15 "$d/mirroring.json" | sed "s/^/$(date -u +%H:%M) /" | tee -a "$OUT/watch.txt" | grep -q ': quiet'; then
    echo "$(date -u +%H:%M) watch-$i quiet: starting the runner" >> "$OUT/watch-runs.txt"
    OUT=$OUT/run-$r POOL_WITH=$pool SINCE=$SINCE MAX_SETS=${MAX_SETS:-3} scripts/bench-mirroring-pooled.sh
    code=$?
    echo "$(date -u +%H:%M) run-$r exit $code" >> "$OUT/watch-runs.txt"
    if [ $code -eq 3 ]; then
      last=$(ls -td "$OUT/run-$r"/slow-* "$OUT/run-$r"/fast-* 2>/dev/null | head -n 1)
      if [ -n "$last" ]; then
        mv "$last" "$(dirname "$last")/unpooled-$(basename "$last")"
        echo "$(date -u +%H:%M) run-$r: $(basename "$last") ended on a noisy probe, kept as unpooled-$(basename "$last")" >> "$OUT/watch-runs.txt"
      fi
    fi
    pool="${pool:+$pool }$OUT/run-$r"
    r=$((r+1))
    [ $code -eq 0 ] && exit 0
  fi
done
exit 3
