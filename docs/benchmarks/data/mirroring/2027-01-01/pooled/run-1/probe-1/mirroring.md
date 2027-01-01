| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 181 | 393 | 6329 | 75000 | 0 | 0.000 | 86.8 | 17.4 |
| 2 | no mirror | 109 | 161 | 266 | 1433 | 75000 | 0 | 0.000 | 79.3 | 17.3 |
| 3 | no mirror | 120 | 182 | 268 | 2106 | 75000 | 0 | 0.000 | 87.1 | 17.4 |
| 4 | no mirror | 115 | 170 | 228 | 802 | 75000 | 0 | 0.000 | 84.4 | 17.7 |
| 5 | no mirror | 114 | 170 | 319 | 4135 | 75000 | 0 | 0.000 | 83.9 | 17.2 |
| 6 | no mirror | 116 | 179 | 263 | 4084 | 75000 | 0 | 0.000 | 85.7 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 175 | 267 | 85.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
