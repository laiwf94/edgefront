| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 177 | 368 | 4312 | 75000 | 0 | 0.000 | 85.5 | 16.8 |
| 2 | no mirror | 126 | 186 | 335 | 2328 | 75000 | 0 | 0.000 | 89.6 | 17.4 |
| 3 | no mirror | 117 | 179 | 305 | 2052 | 75000 | 0 | 0.000 | 86.8 | 17.4 |
| 4 | no mirror | 117 | 174 | 313 | 1825 | 75000 | 0 | 0.000 | 82.5 | 16.8 |
| 5 | no mirror | 122 | 176 | 372 | 4235 | 75000 | 0 | 0.000 | 88.1 | 17.4 |
| 6 | no mirror | 123 | 188 | 1079 | 6785 | 75000 | 0 | 0.000 | 87.7 | 16.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 178 | 352 | 87.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
