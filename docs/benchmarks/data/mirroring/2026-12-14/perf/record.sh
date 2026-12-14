#!/usr/bin/env bash
# record.sh OUT INDEX: perf-record the INDEX-th (0-based) edgefront proxy to start, 10 s after 4 s.
seen=""; i=0
while :; do
  p=$(pgrep -x edgefront | head -1)
  if [ -n "$p" ] && [ "$p" != "$seen" ]; then
    if [ $i -eq $2 ]; then sleep 4; exec perf record -F 2999 -e cpu-clock -p $p -o $1 -q -- sleep 10; fi
    seen=$p; i=$((i+1))
  fi
  sleep 0.1
done
