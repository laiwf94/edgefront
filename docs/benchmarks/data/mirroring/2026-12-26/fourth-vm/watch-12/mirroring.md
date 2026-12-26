| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 102 | 166 | 373 | 1074 | 75000 | 0 | 0.000 | 71.5 | 17.0 |
| 2 | no mirror | 101 | 167 | 362 | 1643 | 75000 | 0 | 0.000 | 70.9 | 16.6 |
| 3 | no mirror | 100 | 156 | 314 | 2227 | 75000 | 0 | 0.000 | 71.3 | 17.1 |
| 4 | no mirror | 97 | 176 | 485 | 3699 | 75000 | 0 | 0.000 | 67.5 | 17.1 |
| 5 | no mirror | 99 | 169 | 365 | 2181 | 75000 | 0 | 0.000 | 70.3 | 17.5 |
| 6 | no mirror | 99 | 156 | 489 | 4233 | 75000 | 0 | 0.000 | 69.6 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 99 | 167 | 369 | 70.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
