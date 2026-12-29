"""Paired summary of rounds.txt: per case, the median over rounds of each
build, the paired new-old change, and the proxy's own part (a copy less its
floor, from the same run)."""
import sys, statistics as st
from collections import defaultdict
d = defaultdict(dict)
for line in open(sys.argv[1]):
    r, v, name, m = line.split()
    d[(int(r), v)][name.split('/')[1]] = float(m)
rounds = sorted({r for r, _ in d})
def series(v, f):
    return [f(d[(r, v)]) for r in rounds]
cases = {
    'get': lambda x: x['get'],
    'get_busy_shadow': lambda x: x['get_busy_shadow'],
    'floor_get': lambda x: x['floor_get'],
    'floor_get_busy_shadow': lambda x: x['floor_get_busy_shadow'],
    'own (get - floor_get)': lambda x: x['get'] - x['floor_get'],
    'own (get_busy_shadow - floor_get_busy_shadow)': lambda x: x['get_busy_shadow'] - x['floor_get_busy_shadow'],
}
print(f"rounds: {len(rounds)}")
print("| case | before (µs) | after (µs) | paired change (min to max) |")
print("|---|---:|---:|---:|")
for c, f in cases.items():
    o, n = series('old', f), series('new', f)
    diff = sorted(b - a for a, b in zip(o, n))
    print(f"| {c} | {st.median(o):.2f} | {st.median(n):.2f} | {st.median(diff):+.2f} ({diff[0]:+.2f} to {diff[-1]:+.2f}) |")
