| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 131 | 187 | 274 | 4600 | 75000 | 0 | 0.000 | 97.3 | 17.2 |
| 2 | no mirror | 119 | 171 | 270 | 2482 | 75000 | 0 | 0.000 | 85.9 | 16.6 |
| 3 | no mirror | 121 | 184 | 310 | 4168 | 75000 | 0 | 0.000 | 85.1 | 17.2 |
| 4 | no mirror | 126 | 188 | 311 | 1992 | 75000 | 0 | 0.000 | 88.5 | 17.5 |
| 5 | no mirror | 137 | 192 | 304 | 3238 | 75000 | 0 | 0.000 | 102.7 | 16.7 |
| 6 | no mirror | 125 | 186 | 1403 | 5718 | 75000 | 0 | 0.000 | 90.9 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 125 | 186 | 307 | 89.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
