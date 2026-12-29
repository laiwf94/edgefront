| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 174 | 365 | 2401 | 75000 | 0 | 0.000 | 92.3 | 17.5 |
| 2 | no mirror | 123 | 183 | 748 | 3959 | 75000 | 0 | 0.000 | 92.1 | 17.5 |
| 3 | no mirror | 119 | 221 | 643 | 3853 | 75000 | 0 | 0.000 | 92.5 | 17.1 |
| 4 | no mirror | 133 | 385 | 3410 | 9805 | 75000 | 0 | 0.000 | 106.7 | 17.7 |
| 5 | no mirror | 119 | 190 | 982 | 3985 | 75000 | 0 | 0.000 | 91.3 | 17.6 |
| 6 | no mirror | 119 | 192 | 600 | 2878 | 75000 | 0 | 0.000 | 92.8 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 191 | 695 | 92.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
