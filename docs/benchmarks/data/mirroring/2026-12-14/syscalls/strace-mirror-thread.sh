#!/usr/bin/env bash
# strace-mirror-thread.sh OUT: strace -c the second edgefront proxy's edgefront-mirror thread for 5 s, 5 s after it starts.
seen=""; i=0
while :; do
  p=$(pgrep -x edgefront | head -1)
  if [ -n "$p" ] && [ "$p" != "$seen" ]; then
    if [ $i -eq 1 ]; then sleep 5; t=$(grep -l edgefront-mirro /proc/$p/task/*/comm | head -1 | cut -d/ -f5); timeout -s INT 5 strace -c -p $t -o $1 ; exit; fi
    seen=$p; i=$((i+1))
  fi
  sleep 0.1
done
