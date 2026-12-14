# Prints, for each sample.py output named on the command line, every run's p99, proxy CPU per request, worker ticks (w) and edgefront-mirror ticks (m).
import json, sys, re
for f in sys.argv[1:]:
    runs = json.load(open(f + ".threads.json"))
    md = open(f + ".md").read()
    rows = re.findall(r"^\| (\d+) \| ([^|]+) \| (\d+) \| (\d+) \|.*\| ([\d.]+) \| ([\d.]+) \|$", md, re.M)
    out = []
    for r, snap in zip(rows, runs):
        w = sum(v for k, v in snap.items() if k.startswith("tokio-rt-worker"))
        m = snap.get("edgefront-mirro", 0)
        out.append(f"{r[1].strip()[:10]}: p99 {r[3]} cpu/req {r[4]} w {w} m {m}")
    print(f, *out, sep="\n  ")
