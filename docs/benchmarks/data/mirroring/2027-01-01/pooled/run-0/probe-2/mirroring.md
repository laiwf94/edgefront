| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 106 | 162 | 267 | 984 | 75000 | 0 | 0.000 | 77.3 | 17.3 |
| 2 | no mirror | 115 | 175 | 330 | 1924 | 75000 | 0 | 0.000 | 83.3 | 17.8 |
| 3 | no mirror | 116 | 185 | 345 | 2757 | 75000 | 0 | 0.000 | 81.9 | 17.7 |
| 4 | no mirror | 119 | 187 | 957 | 4885 | 75000 | 0 | 0.000 | 86.8 | 17.0 |
| 5 | no mirror | 117 | 188 | 502 | 4468 | 75000 | 0 | 0.000 | 82.4 | 17.6 |
| 6 | no mirror | 122 | 189 | 351 | 2481 | 75000 | 0 | 0.000 | 89.2 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 186 | 348 | 82.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
