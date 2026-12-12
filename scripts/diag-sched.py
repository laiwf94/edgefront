#!/usr/bin/env python3
"""Diagnostic only: scheduler counters of the rls target's threads and the
host over the measured part of a run. usage: diag-sched.py DELAY SPAN"""
import glob, os, subprocess, sys, time

delay, span = float(sys.argv[1]), float(sys.argv[2])

def target_pid():
    while True:
        out = subprocess.run(["docker", "ps", "--format", "{{.Names}}"], capture_output=True, text=True).stdout
        names = [n for n in out.split() if n.endswith("-target")]
        if names:
            pid = subprocess.run(["docker", "inspect", "-f", "{{.State.Pid}}", names[0]], capture_output=True, text=True).stdout.strip()
            if pid and pid != "0":
                return int(pid)
        time.sleep(0.2)

def read(p):
    try:
        with open(p) as f:
            return f.read()
    except OSError:
        return None

def threads(pid):
    r = {}
    for t in glob.glob(f"/proc/{pid}/task/*"):
        ss, st, comm = read(t + "/schedstat"), read(t + "/status"), read(t + "/comm")
        if not ss:
            continue
        run, wait, slices = map(int, ss.split())
        vol = invol = 0
        for line in st.splitlines():
            if line.startswith("voluntary_ctxt_switches"): vol = int(line.split()[1])
            if line.startswith("nonvoluntary_ctxt_switches"): invol = int(line.split()[1])
        r[os.path.basename(t)] = (comm.strip(), run, wait, slices, vol, invol)
    return r

def cpus():
    r = {}
    for line in read("/proc/stat").splitlines():
        if line.startswith("cpu") and line[3].isdigit():
            f = line.split()
            r[f[0]] = list(map(int, f[1:]))
    sched = {}
    for line in read("/proc/schedstat").splitlines():
        if line.startswith("cpu"):
            f = line.split()
            sched[f[0]] = (int(f[7]), int(f[8]), int(f[9]))
    return r, sched

def procs():
    r = {}
    for p in glob.glob("/proc/[0-9]*/stat"):
        s = read(p)
        if not s: continue
        comm = s[s.index("(") + 1:s.rindex(")")]
        f = s[s.rindex(")") + 2:].split()
        r[p.split("/")[2]] = (comm, int(f[11]) + int(f[12]), int(f[36]))
    return r

pid = target_pid()
time.sleep(delay)
t0, c0, p0 = threads(pid), cpus(), procs()
time.sleep(span)
t1, c1, p1 = threads(pid), cpus(), procs()
print(f"== target pid {pid}, {span:.0f} s")
print("thread comm run_ms wait_ms slices avg_wait_us vol invol")
for k, v in sorted(t1.items()):
    a = t0.get(k, (v[0], 0, 0, 0, 0, 0))
    run, wait, sl = (v[1] - a[1]) / 1e6, (v[2] - a[2]) / 1e6, v[3] - a[3]
    print(f"{k} {v[0]} {run:.0f} {wait:.1f} {sl} {wait * 1000 / max(sl, 1):.1f} {v[4] - a[4]} {v[5] - a[5]}")
print("cpu user nice sys idle iowait irq softirq steal | run_ms wait_ms slices")
for k in sorted(c1[0]):
    d = [b - a for a, b in zip(c0[0][k], c1[0][k])][:8]
    s = [(b - a) for a, b in zip(c0[1][k], c1[1][k])]
    print(k, *d, "|", f"{s[0] / 1e6:.0f} {s[1] / 1e6:.0f} {s[2]}")
print("top host processes by CPU ticks (comm ticks last_cpu)")
rows = []
for k, v in p1.items():
    a = p0.get(k, (v[0], 0, 0))
    rows.append((v[1] - a[1], v[0], k, v[2]))
for t, comm, k, cpu in sorted(rows, reverse=True)[:15]:
    print(f"  {comm} pid={k} ticks={t} cpu={cpu}")
