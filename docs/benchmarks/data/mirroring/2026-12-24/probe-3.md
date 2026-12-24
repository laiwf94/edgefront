round 1 no mirror: p50 100 us, p99 139 us, p99.9 205 us, 0 failed, 0.000 copies per request
round 2 no mirror: p50 102 us, p99 144 us, p99.9 280 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 99 us, p99 144 us, p99.9 223 us, 0 failed, 0.000 copies per request
round 4 no mirror: p50 98 us, p99 131 us, p99.9 183 us, 0 failed, 0.000 copies per request
round 5 no mirror: p50 102 us, p99 149 us, p99.9 238 us, 0 failed, 0.000 copies per request
round 6 no mirror: p50 100 us, p99 139 us, p99.9 221 us, 0 failed, 0.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 100 | 139 | 205 | 702 | 75000 | 0 | 0.000 | 70.9 | 17.4 |
| 2 | no mirror | 102 | 144 | 280 | 1691 | 75000 | 0 | 0.000 | 72.1 | 16.9 |
| 3 | no mirror | 99 | 144 | 223 | 2170 | 75000 | 0 | 0.000 | 71.2 | 17.4 |
| 4 | no mirror | 98 | 131 | 183 | 1506 | 75000 | 0 | 0.000 | 67.7 | 16.8 |
| 5 | no mirror | 102 | 149 | 238 | 1414 | 75000 | 0 | 0.000 | 73.6 | 17.1 |
| 6 | no mirror | 100 | 139 | 221 | 1253 | 75000 | 0 | 0.000 | 72.9 | 16.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 100 | 141 | 222 | 71.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
