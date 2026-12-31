| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 108 | 281 | 784 | 2587 | 75000 | 0 | 0.000 | 81.5 | 17.1 |
| 2 | no mirror | 100 | 197 | 518 | 2102 | 75000 | 0 | 0.000 | 72.9 | 17.0 |
| 3 | no mirror | 103 | 196 | 391 | 1444 | 75000 | 0 | 0.000 | 76.5 | 16.9 |
| 4 | no mirror | 101 | 181 | 347 | 859 | 75000 | 0 | 0.000 | 74.5 | 17.3 |
| 5 | no mirror | 105 | 218 | 483 | 1152 | 75000 | 0 | 0.000 | 77.7 | 17.1 |
| 6 | no mirror | 101 | 167 | 340 | 4684 | 75000 | 0 | 0.000 | 74.7 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 102 | 196 | 437 | 75.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
