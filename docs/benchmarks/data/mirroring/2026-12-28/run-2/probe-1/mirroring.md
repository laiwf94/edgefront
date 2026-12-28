| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 99 | 147 | 958 | 5833 | 75000 | 0 | 0.000 | 75.9 | 17.2 |
| 2 | no mirror | 100 | 135 | 241 | 4041 | 75000 | 0 | 0.000 | 75.5 | 17.2 |
| 3 | no mirror | 103 | 139 | 214 | 533 | 75000 | 0 | 0.000 | 78.1 | 16.9 |
| 4 | no mirror | 100 | 149 | 186 | 1818 | 75000 | 0 | 0.000 | 77.2 | 16.9 |
| 5 | no mirror | 102 | 139 | 276 | 2029 | 75000 | 0 | 0.000 | 76.0 | 16.4 |
| 6 | no mirror | 101 | 134 | 204 | 1767 | 75000 | 0 | 0.000 | 77.3 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 100 | 139 | 227 | 76.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
