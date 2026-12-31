| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 109 | 193 | 580 | 5956 | 75000 | 0 | 0.000 | 76.1 | 17.0 |
| 2 | no mirror | 108 | 191 | 472 | 2434 | 75000 | 0 | 0.000 | 77.5 | 17.2 |
| 3 | no mirror | 121 | 217 | 543 | 2527 | 75000 | 0 | 0.000 | 88.1 | 17.2 |
| 4 | no mirror | 115 | 252 | 681 | 4230 | 75000 | 0 | 0.000 | 81.7 | 16.8 |
| 5 | no mirror | 115 | 211 | 471 | 4031 | 75000 | 0 | 0.000 | 80.7 | 16.7 |
| 6 | no mirror | 116 | 297 | 599 | 2294 | 75000 | 0 | 0.000 | 82.0 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 115 | 214 | 561 | 81.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
