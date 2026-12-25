| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 118 | 195 | 363 | 3216 | 75000 | 0 | 0.000 | 88.5 | 15.7 |
| 2 | no mirror | 125 | 211 | 608 | 3567 | 75000 | 0 | 0.000 | 94.5 | 15.4 |
| 3 | no mirror | 126 | 210 | 388 | 1855 | 75000 | 0 | 0.000 | 93.9 | 15.6 |
| 4 | no mirror | 131 | 244 | 3473 | 10226 | 75000 | 0 | 0.000 | 97.7 | 15.3 |
| 5 | no mirror | 129 | 221 | 1635 | 4947 | 75000 | 0 | 0.000 | 92.5 | 15.7 |
| 6 | no mirror | 131 | 223 | 997 | 3373 | 75000 | 0 | 0.000 | 96.8 | 15.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 127 | 216 | 803 | 94.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
