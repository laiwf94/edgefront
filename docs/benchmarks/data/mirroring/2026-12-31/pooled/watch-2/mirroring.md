| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 244 | 1346 | 6752 | 75000 | 0 | 0.000 | 83.2 | 17.3 |
| 2 | no mirror | 115 | 186 | 452 | 6237 | 75000 | 0 | 0.000 | 83.5 | 16.0 |
| 3 | no mirror | 123 | 210 | 434 | 1179 | 75000 | 0 | 0.000 | 87.9 | 17.1 |
| 4 | no mirror | 122 | 201 | 430 | 3015 | 75000 | 0 | 0.000 | 88.4 | 17.0 |
| 5 | no mirror | 116 | 193 | 382 | 4209 | 75000 | 0 | 0.000 | 85.2 | 17.4 |
| 6 | no mirror | 114 | 182 | 348 | 4176 | 75000 | 0 | 0.000 | 80.3 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 118 | 197 | 432 | 84.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
