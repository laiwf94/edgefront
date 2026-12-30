| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 125 | 181 | 478 | 3974 | 75000 | 0 | 0.000 | 92.7 | 16.4 |
| 2 | no mirror | 123 | 182 | 400 | 1325 | 75000 | 0 | 0.000 | 90.3 | 17.1 |
| 3 | no mirror | 124 | 185 | 507 | 2843 | 75000 | 0 | 0.000 | 90.8 | 17.1 |
| 4 | no mirror | 124 | 177 | 339 | 1450 | 75000 | 0 | 0.000 | 90.5 | 17.1 |
| 5 | no mirror | 123 | 178 | 390 | 1015 | 75000 | 0 | 0.000 | 93.7 | 16.8 |
| 6 | no mirror | 122 | 183 | 617 | 3827 | 75000 | 0 | 0.000 | 91.5 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 182 | 439 | 91.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
