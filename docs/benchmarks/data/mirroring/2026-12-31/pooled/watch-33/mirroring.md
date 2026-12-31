| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 113 | 213 | 517 | 2213 | 75000 | 0 | 0.000 | 80.7 | 16.1 |
| 2 | no mirror | 107 | 186 | 385 | 1041 | 75000 | 0 | 0.000 | 77.5 | 16.8 |
| 3 | no mirror | 106 | 247 | 597 | 4270 | 75000 | 0 | 0.000 | 76.4 | 17.6 |
| 4 | no mirror | 109 | 203 | 649 | 4250 | 75000 | 0 | 0.000 | 78.9 | 16.8 |
| 5 | no mirror | 104 | 266 | 519 | 4208 | 75000 | 0 | 0.000 | 76.7 | 16.8 |
| 6 | no mirror | 104 | 217 | 639 | 4089 | 75000 | 0 | 0.000 | 72.7 | 16.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 107 | 215 | 558 | 77.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
