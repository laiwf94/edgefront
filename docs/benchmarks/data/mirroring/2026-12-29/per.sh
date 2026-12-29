#!/bin/bash
# per.sh <callgrind out>: sender-thread instructions per copy in the shadow_copy loop.
f=$1
it=$(callgrind_annotate --inclusive=yes $f 2>/dev/null | grep "Bencher>::iter_custom::<shadow::copy" | head -1 | awk '{gsub(",","",$1); print $1}')
n=$(callgrind_annotate --tree=calling $f 2>/dev/null | grep -E ">   .*ShadowConns>::lease \(" | grep -o "([0-9,]*x)" | tr -d '(),x' | sort -n | tail -1)
echo "$f Ir=$it copies=$n per_copy=$((it/n))"
