| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 103 | 169 | 398 | 1608 | 75000 | 0 | 0.000 | 74.1 | 17.1 |
| 2 | no mirror | 99 | 155 | 362 | 3318 | 75000 | 0 | 0.000 | 69.3 | 17.3 |
| 3 | no mirror | 99 | 143 | 251 | 1967 | 75000 | 0 | 0.000 | 69.2 | 16.9 |
| 4 | no mirror | 106 | 147 | 261 | 1626 | 75000 | 0 | 0.000 | 69.7 | 17.1 |
| 5 | no mirror | 102 | 155 | 334 | 2070 | 75000 | 0 | 0.000 | 71.3 | 16.6 |
| 6 | no mirror | 106 | 177 | 439 | 2851 | 75000 | 0 | 0.000 | 76.0 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 103 | 155 | 348 | 70.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
