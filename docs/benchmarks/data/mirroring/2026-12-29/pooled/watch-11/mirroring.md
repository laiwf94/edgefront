| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 176 | 663 | 3946 | 75000 | 0 | 0.000 | 88.0 | 17.2 |
| 2 | no mirror | 119 | 192 | 542 | 4022 | 75000 | 0 | 0.000 | 91.1 | 17.5 |
| 3 | no mirror | 120 | 211 | 574 | 2394 | 75000 | 0 | 0.000 | 89.2 | 17.4 |
| 4 | no mirror | 117 | 200 | 660 | 2712 | 75000 | 0 | 0.000 | 88.8 | 17.4 |
| 5 | no mirror | 118 | 189 | 1034 | 3302 | 75000 | 0 | 0.000 | 89.9 | 17.3 |
| 6 | no mirror | 119 | 179 | 348 | 2877 | 75000 | 0 | 0.000 | 89.7 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 118 | 190 | 617 | 89.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
