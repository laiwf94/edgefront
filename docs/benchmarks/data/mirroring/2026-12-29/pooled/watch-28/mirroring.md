| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 117 | 167 | 491 | 4110 | 75000 | 0 | 0.000 | 88.5 | 17.6 |
| 2 | no mirror | 121 | 185 | 497 | 2973 | 75000 | 0 | 0.000 | 93.2 | 17.1 |
| 3 | no mirror | 118 | 174 | 429 | 2446 | 75000 | 0 | 0.000 | 89.6 | 17.4 |
| 4 | no mirror | 116 | 170 | 361 | 899 | 75000 | 0 | 0.000 | 87.1 | 16.6 |
| 5 | no mirror | 120 | 190 | 929 | 3237 | 75000 | 0 | 0.000 | 91.7 | 17.2 |
| 6 | no mirror | 124 | 195 | 421 | 1164 | 75000 | 0 | 0.000 | 95.6 | 17.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 119 | 180 | 460 | 90.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
