"""paired.py DIR...: for each mirroring.json that `edgefront-bench mirroring`
wrote, the baseline's p99 range, and with --pair A B the p99 and proxy CPU
of mode B against mode A in the same round: the median change and the
distribution-free interval of that median (the order statistics x(k) and
x(n + 1 - k) with the largest k whose binomial coverage is at least 95%,
as mirroring::median_ci takes them)."""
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


def by_round(points, mode):
    return {p["round"]: p for p in points if p["mode"] == mode}


def main(argv):
    pair = None
    if "--pair" in argv:
        i = argv.index("--pair")
        pair = (argv[i + 1], argv[i + 2])
        argv = argv[:i] + argv[i + 3:]
    for path in argv:
        d = json.load(open(path))
        pts = d["points"]
        base = pts[0]["mode"]
        b = [p["p99_us"] for p in pts if p["mode"] == base]
        print(f"{path}: {len(b)} rounds, baseline ({base}) p99 {min(b):.0f} to {max(b):.0f} us"
              f" ({(max(b) / min(b) - 1) * 100:.0f}% apart)")
        if pair:
            a, z = by_round(pts, pair[0]), by_round(pts, pair[1])
            rounds = sorted(set(a) & set(z))
            p99 = [(z[r]["p99_us"] / a[r]["p99_us"] - 1) * 100 for r in rounds]
            cpu = [z[r]["cpu_us_per_request"] - a[r]["cpu_us_per_request"] for r in rounds]
            lo, hi, cover = ci(p99)
            clo, chi, _ = ci(cpu)
            better = sum(x < 0 for x in p99)
            print(f"  {pair[1]} against {pair[0]}, {len(rounds)} rounds: p99 median "
                  f"{statistics.median(p99):+.1f}% ({lo:+.1f}% to {hi:+.1f}%, {cover * 100:.1f}%), "
                  f"better in {better}; proxy CPU {statistics.median(cpu):+.1f} us a request "
                  f"({clo:+.1f} to {chi:+.1f})")


if __name__ == "__main__":
    main(sys.argv[1:])
