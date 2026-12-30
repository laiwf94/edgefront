| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 125 | 269 | 1788 | 6278 | 75000 | 0 | 0.000 | 91.7 | 17.5 |
| 2 | no mirror | 133 | 287 | 3115 | 15822 | 75000 | 0 | 0.000 | 98.9 | 17.2 |
| 3 | no mirror | 120 | 182 | 474 | 4095 | 75000 | 0 | 0.000 | 88.1 | 17.3 |
| 4 | no mirror | 114 | 166 | 469 | 3280 | 75000 | 0 | 0.000 | 85.9 | 17.0 |
| 5 | no mirror | 124 | 262 | 1042 | 3460 | 75000 | 0 | 0.000 | 94.1 | 16.9 |
| 6 | no mirror | 123 | 213 | 1195 | 4061 | 75000 | 0 | 0.000 | 92.0 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 238 | 1118 | 91.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
