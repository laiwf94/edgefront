| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 117 | 182 | 467 | 4175 | 75000 | 0 | 0.000 | 91.6 | 17.4 |
| 2 | no mirror | 112 | 163 | 343 | 1789 | 75000 | 0 | 0.000 | 88.1 | 16.7 |
| 3 | no mirror | 113 | 166 | 379 | 2396 | 75000 | 0 | 0.000 | 85.1 | 17.7 |
| 4 | no mirror | 116 | 172 | 336 | 1338 | 75000 | 0 | 0.000 | 87.7 | 17.2 |
| 5 | no mirror | 113 | 179 | 575 | 3976 | 75000 | 0 | 0.000 | 86.1 | 16.9 |
| 6 | no mirror | 119 | 212 | 1105 | 5022 | 75000 | 0 | 0.000 | 91.6 | 17.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 114 | 175 | 423 | 87.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
