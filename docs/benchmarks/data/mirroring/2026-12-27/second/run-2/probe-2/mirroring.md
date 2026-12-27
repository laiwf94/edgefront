| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 113 | 159 | 234 | 1052 | 75000 | 0 | 0.000 | 80.9 | 17.1 |
| 2 | no mirror | 119 | 171 | 306 | 3995 | 75000 | 0 | 0.000 | 85.1 | 16.6 |
| 3 | no mirror | 121 | 179 | 406 | 3871 | 75000 | 0 | 0.000 | 84.4 | 17.6 |
| 4 | no mirror | 121 | 181 | 281 | 2177 | 75000 | 0 | 0.000 | 85.5 | 17.0 |
| 5 | no mirror | 126 | 181 | 382 | 4090 | 75000 | 0 | 0.000 | 89.6 | 16.9 |
| 6 | no mirror | 118 | 177 | 265 | 1706 | 75000 | 0 | 0.000 | 82.7 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 178 | 294 | 84.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
