| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 99 | 144 | 318 | 1986 | 75000 | 0 | 0.000 | 68.8 | 17.2 |
| 2 | no mirror | 96 | 132 | 201 | 3105 | 75000 | 0 | 0.000 | 66.7 | 17.1 |
| 3 | no mirror | 96 | 133 | 171 | 661 | 75000 | 0 | 0.000 | 68.0 | 17.2 |
| 4 | no mirror | 101 | 147 | 360 | 2092 | 75000 | 0 | 0.000 | 72.0 | 16.9 |
| 5 | no mirror | 99 | 136 | 232 | 3545 | 75000 | 0 | 0.000 | 69.3 | 16.9 |
| 6 | no mirror | 99 | 138 | 251 | 1097 | 75000 | 0 | 0.000 | 69.2 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 99 | 137 | 241 | 69.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
