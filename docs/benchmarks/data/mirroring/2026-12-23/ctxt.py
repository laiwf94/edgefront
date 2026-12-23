"""ctxt.py SAMPLES: per proxy process that ctxt-sample.sh saw, its threads'
voluntary and involuntary context switches and CPU (schedstat) per request
from 3 s after it started to its last full sample, at ctxt-scenario.toml's
5,000 requests a second. Processes alternate between the two modes, round
r starting at mode r mod 2, as edgefront-bench mirroring runs them."""
import collections, sys

runs = collections.OrderedDict()
for line in open(sys.argv[1]):
    t, pid, vol, invol, cpu = map(int, line.split())
    runs.setdefault(pid, []).append((t, vol, invol, cpu))
for i, samples in enumerate(runs.values()):
    samples = [s for s in samples if s[0] >= samples[0][0] + 3000]
    if len(samples) < 4:
        continue
    a, b = samples[0], samples[-2]
    req = 5000 * (b[0] - a[0]) / 1000
    mode = ["no mirror", "fast 100%"][(i // 2 + i % 2) % 2]
    print(f"{mode:9}  voluntary {(b[1] - a[1]) / req:.3f}  involuntary {(b[2] - a[2]) / req:.3f}"
          f"  CPU {(b[3] - a[3]) / 1000 / req:.1f} us a request")
