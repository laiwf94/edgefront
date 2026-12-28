| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 101 | 148 | 341 | 3253 | 75000 | 0 | 0.000 | 74.4 | 17.2 |
| 2 | no mirror | 102 | 168 | 1432 | 4171 | 75000 | 0 | 0.000 | 75.3 | 17.9 |
| 3 | no mirror | 103 | 162 | 524 | 5900 | 75000 | 0 | 0.000 | 76.8 | 17.1 |
| 4 | no mirror | 115 | 217 | 955 | 2716 | 75000 | 0 | 0.000 | 83.1 | 16.5 |
| 5 | no mirror | 108 | 180 | 375 | 4314 | 75000 | 0 | 0.000 | 80.7 | 17.1 |
| 6 | no mirror | 111 | 198 | 582 | 3377 | 75000 | 0 | 0.000 | 82.1 | 16.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 106 | 174 | 553 | 78.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
