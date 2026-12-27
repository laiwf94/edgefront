| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 126 | 176 | 299 | 3338 | 75000 | 0 | 0.000 | 92.9 | 16.7 |
| 2 | no mirror | 118 | 175 | 281 | 1813 | 75000 | 0 | 0.000 | 85.3 | 17.1 |
| 3 | no mirror | 118 | 168 | 259 | 2055 | 75000 | 0 | 0.000 | 85.2 | 16.9 |
| 4 | no mirror | 112 | 167 | 252 | 4029 | 75000 | 0 | 0.000 | 81.9 | 17.4 |
| 5 | no mirror | 108 | 160 | 471 | 4017 | 75000 | 0 | 0.000 | 79.6 | 17.1 |
| 6 | no mirror | 114 | 177 | 379 | 4330 | 75000 | 0 | 0.000 | 84.5 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 171 | 290 | 84.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
