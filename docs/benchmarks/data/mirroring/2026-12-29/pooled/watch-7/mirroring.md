| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 173 | 366 | 1174 | 75000 | 0 | 0.000 | 89.6 | 16.5 |
| 2 | no mirror | 118 | 179 | 463 | 1976 | 75000 | 0 | 0.000 | 91.2 | 17.2 |
| 3 | no mirror | 119 | 204 | 1064 | 6312 | 75000 | 0 | 0.000 | 89.7 | 17.3 |
| 4 | no mirror | 119 | 174 | 505 | 4533 | 75000 | 0 | 0.000 | 91.1 | 17.6 |
| 5 | no mirror | 118 | 174 | 614 | 2716 | 75000 | 0 | 0.000 | 88.7 | 17.2 |
| 6 | no mirror | 120 | 212 | 3299 | 8515 | 75000 | 0 | 0.000 | 90.7 | 17.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 119 | 177 | 560 | 90.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
