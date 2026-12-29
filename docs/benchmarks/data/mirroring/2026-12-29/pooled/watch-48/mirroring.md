| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 196 | 643 | 2421 | 75000 | 0 | 0.000 | 90.7 | 17.3 |
| 2 | no mirror | 121 | 205 | 813 | 3786 | 75000 | 0 | 0.000 | 94.3 | 17.4 |
| 3 | no mirror | 124 | 215 | 2187 | 11545 | 75000 | 0 | 0.000 | 92.9 | 17.2 |
| 4 | no mirror | 124 | 269 | 1585 | 7227 | 75000 | 0 | 0.000 | 93.6 | 17.3 |
| 5 | no mirror | 124 | 279 | 1548 | 4750 | 75000 | 0 | 0.000 | 96.0 | 17.5 |
| 6 | no mirror | 122 | 255 | 1208 | 4954 | 75000 | 0 | 0.000 | 93.9 | 17.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 235 | 1378 | 93.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
