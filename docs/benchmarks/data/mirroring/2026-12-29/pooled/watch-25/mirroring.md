| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 175 | 302 | 949 | 75000 | 0 | 0.000 | 91.6 | 17.2 |
| 2 | no mirror | 123 | 199 | 345 | 1251 | 75000 | 0 | 0.000 | 93.1 | 17.6 |
| 3 | no mirror | 123 | 195 | 906 | 4223 | 75000 | 0 | 0.000 | 93.1 | 17.3 |
| 4 | no mirror | 124 | 202 | 409 | 4288 | 75000 | 0 | 0.000 | 95.1 | 17.2 |
| 5 | no mirror | 119 | 175 | 1476 | 8562 | 75000 | 0 | 0.000 | 89.2 | 17.2 |
| 6 | no mirror | 119 | 174 | 478 | 2122 | 75000 | 0 | 0.000 | 88.7 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 185 | 444 | 92.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
