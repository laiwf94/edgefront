| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 127 | 762 | 2935 | 8933 | 75000 | 0 | 0.000 | 90.0 | 17.1 |
| 2 | no mirror | 119 | 639 | 2900 | 5611 | 75000 | 0 | 0.000 | 86.3 | 16.8 |
| 3 | no mirror | 124 | 483 | 2279 | 3712 | 75000 | 0 | 0.000 | 88.4 | 17.3 |
| 4 | no mirror | 124 | 827 | 2654 | 6782 | 75000 | 0 | 0.000 | 96.0 | 17.5 |
| 5 | no mirror | 118 | 476 | 2041 | 3476 | 75000 | 0 | 0.000 | 89.5 | 16.9 |
| 6 | no mirror | 124 | 430 | 2152 | 4989 | 75000 | 0 | 0.000 | 94.0 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 124 | 561 | 2467 | 89.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
