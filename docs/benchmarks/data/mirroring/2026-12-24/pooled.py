"""pooled.py A B FILE...: mode B's p99 and proxy CPU against mode A in the
same round, over every round of every mirroring.json given, as one sample.
The sets must come from the same build on the same host; rounds pair
within their own file. Prints the median change and the distribution-free
interval of that median, taken as 2026-12-20/quiet/paired.py takes it (the
order statistics x(k) and x(n + 1 - k) with the largest k whose binomial
coverage is at least 95%).

  python3 pooled.py "no mirror" "fast shadow, 100%" fast/mirroring.json fast-2/mirroring.json
"""
import json, math, statistics, sys


def ci(xs):
    xs = sorted(xs)
    n = len(xs)
    best = None
    for k in range(1, n // 2 + 1):
        cover = 1 - 2 * sum(math.comb(n, i) for i in range(k)) / 2 ** n
        if cover >= 0.95:
            best = (k, cover)
    k, cover = best
    return xs[k - 1], xs[n - k], cover


def main(argv):
    a, b, paths = argv[0], argv[1], argv[2:]
    p99, cpu, base = [], [], []
    for path in paths:
        pts = json.load(open(path))["points"]
        x = {p["round"]: p for p in pts if p["mode"] == a}
        z = {p["round"]: p for p in pts if p["mode"] == b}
        for r in sorted(set(x) & set(z)):
            base.append(x[r]["p99_us"])
            p99.append((z[r]["p99_us"] / x[r]["p99_us"] - 1) * 100)
            cpu.append(z[r]["cpu_us_per_request"] - x[r]["cpu_us_per_request"])
    lo, hi, cover = ci(p99)
    clo, chi, _ = ci(cpu)
    print(f"{b} against {a}, {len(p99)} rounds from {len(paths)} sets "
          f"(baseline p99 {min(base):.0f} to {max(base):.0f} us): p99 median "
          f"{statistics.median(p99):+.1f}% ({lo:+.1f}% to {hi:+.1f}%, {cover * 100:.1f}%), "
          f"better in {sum(v < 0 for v in p99)}; proxy CPU {statistics.median(cpu):+.1f} us "
          f"a request ({clo:+.1f} to {chi:+.1f})")


if __name__ == "__main__":
    main(sys.argv[1:])
