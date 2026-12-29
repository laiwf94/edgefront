| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 182 | 420 | 1880 | 75000 | 0 | 0.000 | 89.6 | 17.6 |
| 2 | no mirror | 125 | 195 | 453 | 2784 | 75000 | 0 | 0.000 | 94.8 | 17.2 |
| 3 | no mirror | 119 | 174 | 421 | 3924 | 75000 | 0 | 0.000 | 90.5 | 17.5 |
| 4 | no mirror | 126 | 221 | 1267 | 11433 | 75000 | 0 | 0.000 | 97.3 | 17.3 |
| 5 | no mirror | 121 | 190 | 459 | 3055 | 75000 | 0 | 0.000 | 92.5 | 17.1 |
| 6 | no mirror | 121 | 174 | 332 | 1014 | 75000 | 0 | 0.000 | 93.2 | 16.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 122 | 186 | 437 | 92.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
