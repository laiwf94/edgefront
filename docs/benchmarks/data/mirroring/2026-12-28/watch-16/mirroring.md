| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 109 | 197 | 878 | 3477 | 75000 | 0 | 0.000 | 82.7 | 17.3 |
| 2 | no mirror | 106 | 167 | 891 | 4255 | 75000 | 0 | 0.000 | 78.3 | 17.2 |
| 3 | no mirror | 105 | 140 | 287 | 4007 | 75000 | 0 | 0.000 | 78.9 | 16.8 |
| 4 | no mirror | 105 | 147 | 248 | 4271 | 75000 | 0 | 0.000 | 77.1 | 17.2 |
| 5 | no mirror | 104 | 145 | 232 | 2488 | 75000 | 0 | 0.000 | 75.5 | 16.4 |
| 6 | no mirror | 102 | 139 | 196 | 1262 | 75000 | 0 | 0.000 | 75.9 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 105 | 146 | 267 | 77.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
