#!/bin/bash
# Samples the rls target's threads and the host's CPUs while a run is on.
out=$1
until c=$(docker ps --format '{{.Names}}' | grep -- '-target$' | head -1) && [ -n "$c" ]; do sleep 0.2; done
pid=$(docker inspect -f '{{.State.Pid}}' "$c")
echo "container $c pid $pid" > "$out"
end=$((SECONDS+45))
while [ $SECONDS -lt $end ] && [ -d /proc/$pid ]; do
  echo "T $(date +%s.%N)" >> "$out"
  head -5 /proc/stat >> "$out"
  for t in /proc/$pid/task/*; do echo "th $(basename $t) $(cat $t/comm) $(cat $t/schedstat) $(grep -h ctxt $t/status | awk '{print $2}' | tr '\n' ' ') cpu=$(awk '{print $39}' $t/stat)" >> "$out"; done
  grep -E "^(procs_running|procs_blocked)" /proc/stat >> "$out"
  ps -eo pid,psr,pcpu,comm --sort=-pcpu | head -12 | sed 's/^/ps /' >> "$out"
  sleep 1
done
