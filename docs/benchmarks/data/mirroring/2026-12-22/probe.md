Host probe, 22 December 04:50 UTC (#98): data/mirroring/2026-12-19/host/probe.toml,
six baseline runs on a release build of this change, proxy on CPUs 0-1 and the
harness on 2-3. probe.json has the raw results.

run 1: p50 125 us, p99 239 us, p99.9 1129 us, proxy CPU 94.5 us a request
run 2: p50 147 us, p99 260 us, p99.9 967 us, proxy CPU 111.2 us a request
run 3: p50 134 us, p99 221 us, p99.9 402 us, proxy CPU 94.5 us a request
run 4: p50 131 us, p99 241 us, p99.9 779 us, proxy CPU 98.8 us a request
run 5: p50 133 us, p99 238 us, p99.9 1431 us, proxy CPU 103.1 us a request
run 6: p50 145 us, p99 273 us, p99.9 505 us, proxy CPU 110.1 us a request

p99 221 to 273 us, 24% apart: too noisy for the 20-round p99 runs.
