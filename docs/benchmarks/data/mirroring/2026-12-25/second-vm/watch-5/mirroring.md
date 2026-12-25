| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 631 | 3152 | 5116 | 75000 | 0 | 0.000 | 86.4 | 14.9 |
| 2 | no mirror | 108 | 246 | 2024 | 8020 | 75000 | 0 | 0.000 | 80.4 | 16.0 |
| 3 | no mirror | 121 | 269 | 2230 | 3982 | 75000 | 0 | 0.000 | 90.1 | 15.7 |
| 4 | no mirror | 118 | 464 | 2488 | 5209 | 75000 | 0 | 0.000 | 87.1 | 15.9 |
| 5 | no mirror | 115 | 207 | 1538 | 4440 | 75000 | 0 | 0.000 | 84.9 | 15.9 |
| 6 | no mirror | 101 | 171 | 1980 | 9381 | 75000 | 0 | 0.000 | 73.9 | 15.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 117 | 257 | 2127 | 85.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
