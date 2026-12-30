| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 191 | 393 | 982 | 75000 | 0 | 0.000 | 88.9 | 17.2 |
| 2 | no mirror | 117 | 169 | 481 | 4013 | 75000 | 0 | 0.000 | 87.7 | 16.7 |
| 3 | no mirror | 118 | 170 | 482 | 3878 | 75000 | 0 | 0.000 | 86.9 | 17.2 |
| 4 | no mirror | 115 | 173 | 471 | 3808 | 75000 | 0 | 0.000 | 86.1 | 17.4 |
| 5 | no mirror | 116 | 171 | 333 | 1052 | 75000 | 0 | 0.000 | 86.5 | 16.7 |
| 6 | no mirror | 119 | 183 | 486 | 1892 | 75000 | 0 | 0.000 | 89.5 | 16.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 117 | 172 | 476 | 87.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
