| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 113 | 250 | 33948 | 47011 | 75000 | 0 | 0.000 | 87.3 | 15.8 |
| 2 | no mirror | 118 | 246 | 2071 | 4244 | 75000 | 0 | 0.000 | 89.9 | 16.0 |
| 3 | no mirror | 117 | 198 | 658 | 2499 | 75000 | 0 | 0.000 | 88.1 | 15.6 |
| 4 | no mirror | 126 | 243 | 1220 | 3971 | 75000 | 0 | 0.000 | 94.7 | 15.9 |
| 5 | no mirror | 110 | 205 | 2492 | 6876 | 75000 | 0 | 0.000 | 84.7 | 15.9 |
| 6 | no mirror | 123 | 221 | 960 | 3155 | 75000 | 0 | 0.000 | 92.9 | 15.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 117 | 232 | 1645 | 89.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
