| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 291 | 2206 | 5598 | 75000 | 0 | 0.000 | 86.8 | 14.4 |
| 2 | no mirror | 106 | 201 | 1894 | 5940 | 75000 | 0 | 0.000 | 80.1 | 15.7 |
| 3 | no mirror | 121 | 351 | 2103 | 6011 | 75000 | 0 | 0.000 | 89.7 | 15.9 |
| 4 | no mirror | 127 | 359 | 2370 | 9608 | 75000 | 0 | 0.000 | 96.3 | 15.8 |
| 5 | no mirror | 117 | 439 | 2165 | 7166 | 75000 | 0 | 0.000 | 88.1 | 15.4 |
| 6 | no mirror | 127 | 345 | 1991 | 3568 | 75000 | 0 | 0.000 | 94.1 | 15.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 348 | 2134 | 88.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
