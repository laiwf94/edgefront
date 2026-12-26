| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 99 | 145 | 239 | 1835 | 75000 | 0 | 0.000 | 70.3 | 17.2 |
| 2 | no mirror | 101 | 157 | 835 | 4269 | 75000 | 0 | 0.000 | 71.9 | 17.0 |
| 3 | no mirror | 101 | 153 | 289 | 2089 | 75000 | 0 | 0.000 | 72.7 | 17.1 |
| 4 | no mirror | 107 | 150 | 220 | 1022 | 75000 | 0 | 0.000 | 74.4 | 17.2 |
| 5 | no mirror | 107 | 180 | 553 | 2929 | 75000 | 0 | 0.000 | 77.7 | 17.1 |
| 6 | no mirror | 103 | 146 | 184 | 807 | 75000 | 0 | 0.000 | 74.0 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 102 | 152 | 264 | 73.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
