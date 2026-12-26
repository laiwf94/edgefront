| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 97 | 133 | 294 | 2601 | 75000 | 0 | 0.000 | 67.9 | 17.1 |
| 2 | no mirror | 101 | 163 | 298 | 2712 | 75000 | 0 | 0.000 | 71.6 | 17.3 |
| 3 | no mirror | 102 | 170 | 379 | 2644 | 75000 | 0 | 0.000 | 72.0 | 17.2 |
| 4 | no mirror | 99 | 145 | 306 | 1196 | 75000 | 0 | 0.000 | 69.9 | 17.5 |
| 5 | no mirror | 101 | 180 | 375 | 2131 | 75000 | 0 | 0.000 | 74.3 | 17.2 |
| 6 | no mirror | 100 | 218 | 3002 | 5533 | 75000 | 0 | 0.000 | 71.5 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 100 | 166 | 340 | 71.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
