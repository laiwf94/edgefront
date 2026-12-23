#!/usr/bin/env bash
# ctxt-sample.sh > samples.txt & run ctxt-scenario.toml; python3 ctxt.py samples.txt
# samples every edgefront proxy process: epoch_ms pid vol_ctxt nonvol_ctxt cpu_ns
while true; do
  for p in $(pgrep -f 'release/edgefront proxy'); do
    v=0; n=0; c=0
    for t in /proc/$p/task/*; do
      read a b < <(awk '/^voluntary_ctxt/{v=$2} /^nonvoluntary_ctxt/{n=$2} END{print v,n}' $t/status 2>/dev/null)
      v=$((v+${a:-0})); n=$((n+${b:-0}))
      c=$((c+$(cut -d' ' -f1 $t/schedstat 2>/dev/null || echo 0)))
    done
    echo "$(date +%s%3N) $p $v $n $c"
  done
  sleep 0.5
done
