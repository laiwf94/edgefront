| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 109 | 197 | 343 | 3954 | 75000 | 0 | 0.000 | 84.4 | 16.9 |
| 2 | no mirror | 118 | 238 | 1409 | 3976 | 75000 | 0 | 0.000 | 92.8 | 16.7 |
| 3 | no mirror | 114 | 215 | 831 | 4092 | 75000 | 0 | 0.000 | 88.4 | 17.5 |
| 4 | no mirror | 112 | 208 | 369 | 4045 | 75000 | 0 | 0.000 | 86.3 | 17.1 |
| 5 | no mirror | 108 | 159 | 342 | 4169 | 75000 | 0 | 0.000 | 80.3 | 17.1 |
| 6 | no mirror | 112 | 177 | 397 | 3083 | 75000 | 0 | 0.000 | 83.6 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 112 | 202 | 383 | 85.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
