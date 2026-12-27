| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 90 | 120 | 197 | 3463 | 75000 | 0 | 0.000 | 69.1 | 17.8 |
| 2 | no mirror | 88 | 113 | 167 | 3987 | 75000 | 0 | 0.000 | 66.9 | 17.3 |
| 3 | no mirror | 92 | 127 | 205 | 1343 | 75000 | 0 | 0.000 | 68.8 | 17.2 |
| 4 | no mirror | 92 | 125 | 270 | 816 | 75000 | 0 | 0.000 | 68.1 | 17.2 |
| 5 | no mirror | 90 | 119 | 209 | 1341 | 75000 | 0 | 0.000 | 68.4 | 17.1 |
| 6 | no mirror | 90 | 119 | 180 | 1760 | 75000 | 0 | 0.000 | 69.1 | 17.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 90 | 120 | 201 | 68.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
