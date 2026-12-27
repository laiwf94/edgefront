| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 97 | 168 | 337 | 4149 | 75000 | 0 | 0.000 | 75.6 | 17.4 |
| 2 | no mirror | 96 | 167 | 318 | 1820 | 75000 | 0 | 0.000 | 74.9 | 17.4 |
| 3 | no mirror | 94 | 148 | 224 | 1541 | 75000 | 0 | 0.000 | 70.7 | 17.7 |
| 4 | no mirror | 90 | 173 | 1039 | 3872 | 75000 | 0 | 0.000 | 69.6 | 17.8 |
| 5 | no mirror | 96 | 130 | 208 | 3146 | 75000 | 0 | 0.000 | 72.4 | 17.5 |
| 6 | no mirror | 93 | 143 | 401 | 4127 | 75000 | 0 | 0.000 | 69.9 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 95 | 158 | 328 | 71.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
