"""summary.py DIR: for each perf.data written by run.sh, the proxy's samples
on its workers, the workers' samples under server::tee (the copy's whole
share of the primary's path: sampling, reserve, building the copy and
handing it over), and the mirror thread's samples, then the medians per
build and mode. perf runs at 2999 Hz for 10 s of 5,000 requests a second,
so a sample over 50,000 requests is 6.67 ns a request.
Needs PERF (default perf)."""
import collections, os, re, statistics, subprocess, sys

PERF = os.environ.get("PERF", "perf")
TEE = "15edgefront_proxy6server3tee"
NS_PER_SAMPLE_PER_REQUEST = 1e9 / 2999 / 50_000


def stacks(path):
    out = subprocess.run(
        [PERF, "script", "-i", path, "-F", "comm,ip,sym"],
        capture_output=True, text=True, check=True).stdout
    for block in out.split("\n\n"):
        lines = [l.strip() for l in block.strip().split("\n") if l.strip()]
        if lines:
            yield lines[0], [l.split(None, 1)[-1] for l in lines[1:]]


def one(path):
    workers = in_tee = mirror = 0
    below = collections.Counter()
    for head, frames in stacks(path):
        if head.startswith("tokio-rt-worker"):
            workers += 1
            idx = [i for i, f in enumerate(frames) if TEE in f]
            if idx:
                in_tee += 1
                i = idx[-1]
                below[frames[i - 1] if i > 0 else "(tee itself)"] += 1
        elif head.startswith("edgefront-mirro"):
            mirror += 1
    return workers, in_tee, mirror, below


def short(sym):
    names = re.findall(r"\d+([A-Za-z_][A-Za-z0-9_]*)", sym)
    return "::".join(names[-3:]) if names else sym


def main(d):
    rows = collections.defaultdict(list)
    belows = collections.defaultdict(collections.Counter)
    for f in sorted(os.listdir(d)):
        m = re.match(r"(before|after)-(\d+)-(\d+)\.data$", f)
        if not m:
            continue
        w, t, mt, below = one(os.path.join(d, f))
        key = (m[1], int(m[2]))
        rows[key].append((w, t, mt))
        belows[key].update(below)
        print(f"{f}: workers {w}, under tee {t}, mirror thread {mt}")
    print()
    print("| build | mirrored | workers (samples) | under tee (samples) | under tee (ns a request) | mirror thread (samples) |")
    print("|---|---:|---|---|---:|---|")
    for key in sorted(rows, key=lambda k: (k[1], k[0] != "before")):
        r = rows[key]
        tee = [x[1] for x in r]
        print(f"| {key[0]} | {key[1]}% | {', '.join(str(x[0]) for x in r)} "
              f"| {', '.join(map(str, tee))} "
              f"| {statistics.median(tee) * NS_PER_SAMPLE_PER_REQUEST:.0f} "
              f"| {', '.join(str(x[2]) for x in r)} |")
    for key in sorted(belows, key=lambda k: (k[1], k[0] != "before")):
        print(f"\n{key[0]}, {key[1]}%: under tee, by the function it called (all runs)")
        for sym, n in belows[key].most_common(10):
            print(f"  {n:5d}  {short(sym)}")


main(sys.argv[1])
