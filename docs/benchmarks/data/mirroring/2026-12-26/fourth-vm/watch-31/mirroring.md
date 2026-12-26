| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 110 | 170 | 399 | 2984 | 75000 | 0 | 0.000 | 77.9 | 17.0 |
| 2 | no mirror | 102 | 140 | 352 | 3548 | 75000 | 0 | 0.000 | 70.5 | 17.0 |
| 3 | no mirror | 102 | 158 | 276 | 1671 | 75000 | 0 | 0.000 | 74.3 | 17.2 |
| 4 | no mirror | 105 | 160 | 286 | 1446 | 75000 | 0 | 0.000 | 71.6 | 16.5 |
| 5 | no mirror | 111 | 165 | 263 | 3403 | 75000 | 0 | 0.000 | 80.1 | 16.4 |
| 6 | no mirror | 110 | 209 | 2107 | 5690 | 75000 | 0 | 0.000 | 77.9 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 107 | 162 | 319 | 76.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
