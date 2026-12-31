| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 113 | 324 | 4313 | 9149 | 75000 | 0 | 0.000 | 80.0 | 17.1 |
| 2 | no mirror | 124 | 284 | 645 | 3904 | 75000 | 0 | 0.000 | 87.7 | 17.5 |
| 3 | no mirror | 119 | 313 | 1004 | 4050 | 75000 | 0 | 0.000 | 83.5 | 17.1 |
| 4 | no mirror | 117 | 292 | 785 | 4181 | 75000 | 0 | 0.000 | 84.5 | 17.1 |
| 5 | no mirror | 121 | 236 | 852 | 4326 | 75000 | 0 | 0.000 | 86.1 | 17.0 |
| 6 | no mirror | 114 | 263 | 1406 | 9965 | 75000 | 0 | 0.000 | 81.7 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 118 | 288 | 928 | 84.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
