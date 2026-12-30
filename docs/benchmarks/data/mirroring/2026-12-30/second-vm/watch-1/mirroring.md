| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 184 | 2695 | 4768 | 75000 | 0 | 0.000 | 87.7 | 16.8 |
| 2 | no mirror | 122 | 182 | 391 | 1720 | 75000 | 0 | 0.000 | 89.7 | 17.1 |
| 3 | no mirror | 119 | 183 | 536 | 1559 | 75000 | 0 | 0.000 | 88.8 | 16.9 |
| 4 | no mirror | 115 | 173 | 367 | 2720 | 75000 | 0 | 0.000 | 89.1 | 17.0 |
| 5 | no mirror | 118 | 188 | 574 | 3748 | 75000 | 0 | 0.000 | 89.3 | 16.1 |
| 6 | no mirror | 117 | 251 | 966 | 3383 | 75000 | 0 | 0.000 | 89.2 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 118 | 183 | 555 | 89.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
