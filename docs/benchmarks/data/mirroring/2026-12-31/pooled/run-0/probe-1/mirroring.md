| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 201 | 530 | 5301 | 75000 | 0 | 0.000 | 88.7 | 17.1 |
| 2 | no mirror | 113 | 248 | 878 | 4106 | 75000 | 0 | 0.000 | 80.7 | 17.1 |
| 3 | no mirror | 114 | 195 | 527 | 2223 | 75000 | 0 | 0.000 | 83.6 | 17.3 |
| 4 | no mirror | 125 | 199 | 434 | 2625 | 75000 | 0 | 0.000 | 85.9 | 16.9 |
| 5 | no mirror | 119 | 199 | 481 | 4303 | 75000 | 0 | 0.000 | 86.8 | 17.1 |
| 6 | no mirror | 112 | 197 | 505 | 4190 | 75000 | 0 | 0.000 | 80.5 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 199 | 516 | 84.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
