#!/bin/bash
# rounds.sh N: N interleaved rounds of the old and new shadow bench builds,
# one line per case: round build case median_us.
for r in $(seq 1 $1); do
  for v in old new; do
    ./shadow-$v --bench --warm-up-time 1 --measurement-time 3 '^shadow_copy/(get|get_busy_shadow|floor_get|floor_get_busy_shadow)$' 2>/dev/null \
    | awk -v r=$r -v v=$v '/^shadow_copy\//{name=$1} /time:/{for(i=1;i<=NF;i++) if($i ~ /^\[/){m=$(i+2); u=$(i+3); if(u=="ns") m/=1000; print r, v, name, m}}'
  done
done
