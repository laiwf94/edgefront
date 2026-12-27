| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 89 | 122 | 216 | 2088 | 75000 | 0 | 0.000 | 66.9 | 17.8 |
| 2 | no mirror | 89 | 139 | 352 | 3958 | 75000 | 0 | 0.000 | 67.2 | 16.9 |
| 3 | no mirror | 93 | 189 | 466 | 4138 | 75000 | 0 | 0.000 | 72.7 | 17.7 |
| 4 | no mirror | 89 | 185 | 1368 | 4412 | 75000 | 0 | 0.000 | 68.7 | 16.8 |
| 5 | no mirror | 88 | 123 | 206 | 4064 | 75000 | 0 | 0.000 | 66.9 | 16.6 |
| 6 | no mirror | 87 | 116 | 151 | 582 | 75000 | 0 | 0.000 | 65.6 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 89 | 131 | 284 | 67.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
