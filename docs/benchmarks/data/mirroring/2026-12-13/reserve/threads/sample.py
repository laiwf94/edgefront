# Runs edgefront-bench mirroring (proxy on CPUs 0-1, harness on 2-3) and
# samples the CPU ticks of every thread of each proxy it starts, once a
# second, keeping the last sample of each proxy (docs/benchmarks/mirroring.md).
# Usage, from the repository root: python3 sample.py BIN SCENARIO OUT
import os, sys, subprocess, time, glob, json
binp, scen, out = sys.argv[1:4]
name = os.path.basename(binp)
bench = subprocess.Popen(["taskset","-c","2-3","target/release/edgefront-bench","mirroring","--scenario",scen,
    "--edgefront",binp,"--proxy-cpus","0-1"], stdout=open(out+".md","w"), stderr=subprocess.STDOUT)
last = {}; order = []
while bench.poll() is None:
    for d in glob.glob("/proc/[0-9]*"):
        try:
            if open(d+"/comm").read().strip() != name: continue
        except OSError: continue
        pid = int(d[6:]); snap = {}
        for t in glob.glob(d+"/task/*"):
            try:
                comm = open(t+"/comm").read().strip()
                f = open(t+"/stat").read().rsplit(")",1)[1].split()
                snap[comm] = snap.get(comm,0) + int(f[11]) + int(f[12])
            except OSError: pass
        if snap:
            if pid not in last: order.append(pid)
            last[pid] = snap
    time.sleep(1)
json.dump([last[p] for p in order], open(out+".threads.json","w"))
