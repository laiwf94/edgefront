"""summary.py DIR: for each perf.data written by
../../2026-12-15/workers/run.sh, the proxy's samples on its workers, the
workers' samples under server::tee (everything a copy costs a worker),
under the shadow's MirrorTarget::reserve (the balancer pick and the
connection lease) and under Balancer::pick, split into the picks for
copies (under tee) and the picks for the primaries themselves. Then the
medians per build and mode. perf runs at 2999 Hz for 10 s of 5,000
requests a second, so a sample over 50,000 requests is 6.67 ns a
request. Needs PERF (default perf)."""
import collections, os, re, statistics, subprocess, sys

PERF = os.environ.get("PERF", "perf")
TEE = "15edgefront_proxy6server3tee"
RESERVE = "12MirrorTarget7reserve"
PICK = "8Balancer4pick"
NS = 1e9 / 2999 / 50_000
COLS = ("workers", "tee", "reserve", "copy pick", "primary pick")


def stacks(path):
    out = subprocess.run(
        [PERF, "script", "-i", path, "-F", "comm,ip,sym"],
        capture_output=True, text=True, check=True).stdout
    for block in out.split("\n\n"):
        lines = [l.strip() for l in block.strip().split("\n") if l.strip()]
        if lines:
            yield lines[0], [l.split(None, 1)[-1] for l in lines[1:]]


def one(path):
    c = collections.Counter()
    for head, frames in stacks(path):
        if not head.startswith("tokio-rt-worker"):
            continue
        c["workers"] += 1
        has = lambda s: any(s in f for f in frames)
        in_tee = has(TEE)
        c["tee"] += in_tee
        c["reserve"] += has(RESERVE)
        if has(PICK):
            c["copy pick" if in_tee else "primary pick"] += 1
    return c


def main(d):
    rows = collections.defaultdict(list)
    for f in sorted(os.listdir(d)):
        m = re.match(r"(before|after)-(\d+)-(\d+)\.data$", f)
        if not m:
            continue
        c = one(os.path.join(d, f))
        rows[(m[1], int(m[2]))].append(c)
        print(f + ": " + ", ".join(f"{k} {c[k]}" for k in COLS))
    print()
    print("| build | mirrored | " + " | ".join(f"{k} (samples)" for k in COLS)
          + " | tee (ns a request) | reserve (ns a request) | primary pick (ns a request) |")
    print("|---|---:|" + "---|" * len(COLS) + "---:|---:|---:|")
    for key in sorted(rows, key=lambda k: (k[1], k[0] != "before")):
        r = rows[key]
        med = lambda k: statistics.median(x[k] for x in r) * NS
        print(f"| {key[0]} | {key[1]}% | "
              + " | ".join(", ".join(str(x[k]) for x in r) for k in COLS)
              + f" | {med('tee'):.0f} | {med('reserve'):.0f} | {med('primary pick'):.0f} |")


main(sys.argv[1])
