| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 117 | 182 | 393 | 2355 | 75000 | 0 | 0.000 | 87.1 | 17.1 |
| 2 | no mirror | 123 | 225 | 857 | 4190 | 75000 | 0 | 0.000 | 94.4 | 16.8 |
| 3 | no mirror | 124 | 210 | 552 | 4055 | 75000 | 0 | 0.000 | 93.6 | 16.4 |
| 4 | no mirror | 118 | 196 | 756 | 4571 | 75000 | 0 | 0.000 | 88.9 | 17.4 |
| 5 | no mirror | 122 | 201 | 738 | 3101 | 75000 | 0 | 0.000 | 89.7 | 16.2 |
| 6 | no mirror | 120 | 177 | 425 | 4067 | 75000 | 0 | 0.000 | 89.1 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 198 | 645 | 89.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
