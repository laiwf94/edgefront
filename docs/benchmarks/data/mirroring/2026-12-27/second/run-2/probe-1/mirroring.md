| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 115 | 166 | 237 | 1001 | 75000 | 0 | 0.000 | 82.7 | 17.0 |
| 2 | no mirror | 124 | 184 | 284 | 1270 | 75000 | 0 | 0.000 | 91.2 | 17.3 |
| 3 | no mirror | 118 | 175 | 264 | 902 | 75000 | 0 | 0.000 | 82.4 | 17.0 |
| 4 | no mirror | 124 | 190 | 269 | 992 | 75000 | 0 | 0.000 | 85.3 | 17.1 |
| 5 | no mirror | 125 | 177 | 289 | 2850 | 75000 | 0 | 0.000 | 88.7 | 16.9 |
| 6 | no mirror | 128 | 188 | 299 | 1583 | 75000 | 0 | 0.000 | 93.9 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 124 | 181 | 276 | 87.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
