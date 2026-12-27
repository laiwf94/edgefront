#!/usr/bin/env bash
# Probe the host for MINUTES (80); on a quiet probe start
# scripts/bench-mirroring-pooled.sh (MAX_SETS pairs) as run-N. Used on 26 and 27 December (#98).
set -u
cd "$(git rev-parse --show-toplevel)"
OUT=${WATCH_OUT:-docs/benchmarks/data/mirroring/2026-12-27}
PROBE=docs/benchmarks/data/mirroring/2026-12-19/host/probe.toml
bench=target/release/edgefront-bench
mkdir -p "$OUT"
end=$(( $(date +%s) + ${MINUTES:-80} * 60 ))
i=0; r=0
while [ "$(date +%s)" -lt "$end" ]; do
  i=$((i+1)); d="$OUT/watch-$i"; mkdir -p "$d"
  taskset -c 2-3 "$bench" mirroring --scenario "$PROBE" --edgefront target/release/edgefront --proxy-cpus 0-1 --json "$d/mirroring.json" > "$d/mirroring.md"
  if "$bench" mirroring-quiet --max-spread 15 "$d/mirroring.json" | sed "s/^/$(date -u +%H:%M) /" | tee -a "$OUT/watch.txt" | grep -q ': quiet'; then
    echo "$(date -u +%H:%M) watch-$i quiet: starting the runner" >> "$OUT/watch-runs.txt"
    OUT=$OUT/run-$r POOL_WITH=${POOL_WITH:-docs/benchmarks/data/mirroring/2026-12-24} SINCE=0ebfcff MAX_SETS=${MAX_SETS:-1} scripts/bench-mirroring-pooled.sh
    code=$?
    echo "$(date -u +%H:%M) run-$r exit $code" >> "$OUT/watch-runs.txt"
    r=$((r+1))
    [ $code -eq 0 ] && exit 0
  fi
done
exit 3
