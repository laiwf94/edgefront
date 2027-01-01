| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 95 | 140 | 2304 | 6293 | 75000 | 0 | 0.000 | 67.1 | 15.6 |
| 2 | no mirror | 96 | 140 | 182 | 720 | 75000 | 0 | 0.000 | 66.3 | 15.5 |
| 3 | no mirror | 99 | 146 | 294 | 2176 | 75000 | 0 | 0.000 | 66.7 | 14.6 |
| 4 | no mirror | 95 | 139 | 164 | 459 | 75000 | 0 | 0.000 | 66.8 | 16.0 |
| 5 | no mirror | 101 | 151 | 221 | 1111 | 75000 | 0 | 0.000 | 69.3 | 15.6 |
| 6 | no mirror | 98 | 140 | 171 | 845 | 75000 | 0 | 0.000 | 68.8 | 15.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 97 | 140 | 202 | 66.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
