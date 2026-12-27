| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 100 | 134 | 2998 | 7703 | 75000 | 0 | 0.000 | 70.1 | 17.4 |
| 2 | no mirror | 103 | 139 | 225 | 1239 | 75000 | 0 | 0.000 | 72.1 | 17.0 |
| 3 | no mirror | 113 | 148 | 265 | 1574 | 75000 | 0 | 0.000 | 75.6 | 17.7 |
| 4 | no mirror | 102 | 143 | 1032 | 3992 | 75000 | 0 | 0.000 | 71.9 | 17.2 |
| 5 | no mirror | 102 | 139 | 231 | 1688 | 75000 | 0 | 0.000 | 73.5 | 16.9 |
| 6 | no mirror | 101 | 143 | 283 | 977 | 75000 | 0 | 0.000 | 69.6 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 102 | 141 | 274 | 72.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
