| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 115 | 179 | 791 | 4154 | 75000 | 0 | 0.000 | 87.6 | 17.6 |
| 2 | no mirror | 120 | 190 | 1241 | 7702 | 75000 | 0 | 0.000 | 91.2 | 17.3 |
| 3 | no mirror | 117 | 169 | 433 | 6128 | 75000 | 0 | 0.000 | 88.9 | 17.1 |
| 4 | no mirror | 118 | 168 | 458 | 3825 | 75000 | 0 | 0.000 | 87.9 | 17.3 |
| 5 | no mirror | 117 | 187 | 1782 | 6410 | 75000 | 0 | 0.000 | 88.4 | 16.6 |
| 6 | no mirror | 117 | 178 | 457 | 2250 | 75000 | 0 | 0.000 | 89.2 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 117 | 179 | 624 | 88.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
