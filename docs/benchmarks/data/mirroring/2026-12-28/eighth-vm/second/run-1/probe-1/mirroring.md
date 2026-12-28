| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 101 | 139 | 259 | 3991 | 75000 | 0 | 0.000 | 74.7 | 17.3 |
| 2 | no mirror | 99 | 139 | 242 | 4066 | 75000 | 0 | 0.000 | 74.1 | 17.5 |
| 3 | no mirror | 101 | 140 | 281 | 3975 | 75000 | 0 | 0.000 | 75.7 | 17.2 |
| 4 | no mirror | 100 | 137 | 1447 | 3987 | 75000 | 0 | 0.000 | 75.5 | 17.4 |
| 5 | no mirror | 95 | 130 | 251 | 4050 | 75000 | 0 | 0.000 | 70.9 | 17.4 |
| 6 | no mirror | 98 | 139 | 352 | 4169 | 75000 | 0 | 0.000 | 74.8 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 99 | 139 | 270 | 74.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
