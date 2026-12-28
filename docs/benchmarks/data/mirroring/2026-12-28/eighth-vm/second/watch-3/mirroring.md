| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 99 | 139 | 191 | 747 | 75000 | 0 | 0.000 | 75.6 | 17.5 |
| 2 | no mirror | 98 | 133 | 201 | 4215 | 75000 | 0 | 0.000 | 73.7 | 16.9 |
| 3 | no mirror | 98 | 145 | 1047 | 5442 | 75000 | 0 | 0.000 | 74.5 | 17.3 |
| 4 | no mirror | 102 | 147 | 350 | 3947 | 75000 | 0 | 0.000 | 75.7 | 17.2 |
| 5 | no mirror | 97 | 141 | 223 | 3889 | 75000 | 0 | 0.000 | 73.6 | 17.0 |
| 6 | no mirror | 96 | 129 | 259 | 6031 | 75000 | 0 | 0.000 | 72.4 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 98 | 140 | 241 | 74.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
