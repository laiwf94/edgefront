| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 117 | 180 | 1924 | 14417 | 75000 | 0 | 0.000 | 89.9 | 17.2 |
| 2 | no mirror | 118 | 179 | 407 | 2474 | 75000 | 0 | 0.000 | 88.3 | 17.1 |
| 3 | no mirror | 121 | 190 | 1901 | 4125 | 75000 | 0 | 0.000 | 92.1 | 17.2 |
| 4 | no mirror | 119 | 181 | 347 | 1442 | 75000 | 0 | 0.000 | 90.8 | 17.3 |
| 5 | no mirror | 115 | 173 | 367 | 3221 | 75000 | 0 | 0.000 | 87.3 | 17.2 |
| 6 | no mirror | 118 | 177 | 453 | 3699 | 75000 | 0 | 0.000 | 85.6 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 118 | 179 | 430 | 89.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
