#!/usr/bin/env bash
# record.sh OUT INDEX: perf-record, with frame-pointer call graphs, the
# INDEX-th (0-based) edgefront proxy to start, for 10 s after 4 s.
PERF=${PERF:-perf}
seen=""; i=0
while :; do
  p=$(pgrep -x edgefront | head -1)
  if [ -n "$p" ] && [ "$p" != "$seen" ]; then
    if [ "$i" -eq "$2" ]; then sleep 4; exec "$PERF" record -F 2999 -e cpu-clock -g -p "$p" -o "$1" -q -- sleep 10; fi
    seen=$p; i=$((i+1))
  fi
  sleep 0.1
done
