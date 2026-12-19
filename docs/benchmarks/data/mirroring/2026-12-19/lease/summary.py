"""summary.py DIR: for each perf.data that run.sh (data/mirroring/2026-12-15/
workers) wrote, the proxy workers' samples: all of them, those under
server::tee (a copy's whole share of the primary's path), under the
shadow's reserve (its balancer pick and connection lease), and under
ShadowConns::lease; then the medians per build and mode. perf runs at
2999 Hz for 10 s of 5,000 requests a second, so a sample over 50,000
requests is 6.67 ns a request. Needs PERF (default perf)."""
import collections, os, re, statistics, subprocess, sys

PERF = os.environ.get("PERF", "perf")
NS = 1e9 / 2999 / 50_000
COLS = {
    "tee": "15edgefront_proxy6server3tee",
    "reserve": "MirrorTarget7reserve",
    "lease": "ShadowConns5lease",
}


def stacks(path):
    out = subprocess.run(
        [PERF, "script", "-i", path, "-F", "comm,ip,sym"],
        capture_output=True, text=True, check=True).stdout
    for block in out.split("\n\n"):
        lines = [l.strip() for l in block.strip().split("\n") if l.strip()]
        if lines:
            yield lines[0], [l.split(None, 1)[-1] for l in lines[1:]]


def one(path):
    n = collections.Counter()
    for head, frames in stacks(path):
        if not head.startswith("tokio-rt-worker"):
            continue
        n["workers"] += 1
        for col, pat in COLS.items():
            if any(pat in f for f in frames):
                n[col] += 1
    return n


def main(d):
    rows = collections.defaultdict(list)
    for f in sorted(os.listdir(d)):
        m = re.match(r"(before|after)-(\d+)-(\d+)\.data$", f)
        if not m:
            continue
        n = one(os.path.join(d, f))
        rows[(m[1], int(m[2]))].append(n)
        print(f"{f}: " + ", ".join(f"{k} {n[k]}" for k in ["workers", *COLS]))
    print()
    print("| build | mirrored | workers | " + " | ".join(f"under {c}" for c in COLS)
          + " | " + " | ".join(f"{c} (ns a request)" for c in COLS) + " |")
    print("|---|---:|---|" + "---|" * len(COLS) + "---:|" * len(COLS))
    for key in sorted(rows, key=lambda k: (k[1], k[0] != "before")):
        r = rows[key]
        cells = [", ".join(str(x[c]) for x in r) for c in ["workers", *COLS]]
        meds = [f"{statistics.median(x[c] for x in r) * NS:.0f}" for c in COLS]
        print(f"| {key[0]} | {key[1]}% | " + " | ".join(cells) + " | " + " | ".join(meds) + " |")


if __name__ == "__main__":
    main(sys.argv[1])
