| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 96 | 134 | 172 | 686 | 75000 | 0 | 0.000 | 70.8 | 17.3 |
| 2 | no mirror | 94 | 138 | 280 | 2077 | 75000 | 0 | 0.000 | 71.2 | 17.2 |
| 3 | no mirror | 97 | 159 | 241 | 4146 | 75000 | 0 | 0.000 | 74.3 | 17.5 |
| 4 | no mirror | 93 | 137 | 341 | 1338 | 75000 | 0 | 0.000 | 70.7 | 17.3 |
| 5 | no mirror | 96 | 178 | 520 | 2580 | 75000 | 0 | 0.000 | 73.6 | 17.4 |
| 6 | no mirror | 94 | 171 | 252 | 4120 | 75000 | 0 | 0.000 | 71.9 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 95 | 148 | 266 | 71.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
