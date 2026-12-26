| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 99 | 134 | 204 | 1250 | 75000 | 0 | 0.000 | 68.5 | 17.2 |
| 2 | no mirror | 99 | 136 | 215 | 631 | 75000 | 0 | 0.000 | 70.8 | 17.2 |
| 3 | no mirror | 102 | 156 | 310 | 1729 | 75000 | 0 | 0.000 | 71.2 | 17.1 |
| 4 | no mirror | 108 | 217 | 425 | 1170 | 75000 | 0 | 0.000 | 78.8 | 16.7 |
| 5 | no mirror | 104 | 160 | 321 | 978 | 75000 | 0 | 0.000 | 72.5 | 16.8 |
| 6 | no mirror | 109 | 154 | 248 | 1942 | 75000 | 0 | 0.000 | 72.9 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 103 | 155 | 279 | 71.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
