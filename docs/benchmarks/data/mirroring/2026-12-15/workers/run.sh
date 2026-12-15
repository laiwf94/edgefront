#!/usr/bin/env bash
# run.sh BEFORE AFTER ROUNDS OUT: profiles both builds (each built with
# CARGO_PROFILE_RELEASE_DEBUG=line-tables-only and
# RUSTFLAGS="-C force-frame-pointers=yes") at 10% and 100% mirrored, the
# builds taking turns and swapping which goes first each round. The
# binaries are copied to edgefront so record.sh finds them by name.
# Run from the repository root.
set -euo pipefail
here=$(dirname "$0")
mkdir -p "$4" /tmp/workers-bin
for r in $(seq 1 "$3"); do
  if (( r % 2 )); then order="before after"; else order="after before"; fi
  for b in $order; do
    if [ $b = before ]; then bin=$1; else bin=$2; fi
    mkdir -p /tmp/workers-bin/$b; cp "$bin" /tmp/workers-bin/$b/edgefront
    for n in 10 100; do
      taskset -c 2-3 "$here/record.sh" "$4/$b-$n-$r.data" 1 &
      taskset -c 2-3 target/release/edgefront-bench mirroring --scenario "$here/scenario-$n.toml" \
        --edgefront /tmp/workers-bin/$b/edgefront --proxy-cpus 0-1 2>&1 | grep '^round' | sed "s/^/$b $r /"
      wait || true
    done
  done
done
