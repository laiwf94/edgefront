| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 101 | 137 | 1339 | 4431 | 75000 | 0 | 0.000 | 76.1 | 17.3 |
| 2 | no mirror | 102 | 145 | 206 | 1444 | 75000 | 0 | 0.000 | 77.7 | 17.4 |
| 3 | no mirror | 102 | 141 | 200 | 2602 | 75000 | 0 | 0.000 | 77.9 | 16.7 |
| 4 | no mirror | 102 | 141 | 200 | 4119 | 75000 | 0 | 0.000 | 76.9 | 17.1 |
| 5 | no mirror | 104 | 149 | 832 | 4440 | 75000 | 0 | 0.000 | 79.3 | 17.1 |
| 6 | no mirror | 105 | 163 | 946 | 4224 | 75000 | 0 | 0.000 | 80.4 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 102 | 143 | 519 | 77.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
