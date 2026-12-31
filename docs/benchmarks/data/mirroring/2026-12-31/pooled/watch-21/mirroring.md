| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 111 | 255 | 559 | 1444 | 75000 | 0 | 0.000 | 76.7 | 17.0 |
| 2 | no mirror | 107 | 244 | 695 | 4638 | 75000 | 0 | 0.000 | 75.9 | 17.3 |
| 3 | no mirror | 109 | 243 | 716 | 2378 | 75000 | 0 | 0.000 | 77.7 | 17.1 |
| 4 | no mirror | 102 | 223 | 562 | 3927 | 75000 | 0 | 0.000 | 73.1 | 17.1 |
| 5 | no mirror | 109 | 215 | 488 | 2791 | 75000 | 0 | 0.000 | 78.5 | 17.1 |
| 6 | no mirror | 113 | 213 | 505 | 4070 | 75000 | 0 | 0.000 | 78.0 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 109 | 233 | 560 | 77.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
