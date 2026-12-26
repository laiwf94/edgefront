| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 100 | 150 | 614 | 5399 | 75000 | 0 | 0.000 | 70.5 | 17.5 |
| 2 | no mirror | 102 | 156 | 341 | 2825 | 75000 | 0 | 0.000 | 71.9 | 16.9 |
| 3 | no mirror | 102 | 154 | 384 | 2853 | 75000 | 0 | 0.000 | 73.7 | 17.4 |
| 4 | no mirror | 100 | 142 | 227 | 1055 | 75000 | 0 | 0.000 | 72.4 | 17.4 |
| 5 | no mirror | 99 | 141 | 328 | 4150 | 75000 | 0 | 0.000 | 69.9 | 17.1 |
| 6 | no mirror | 96 | 127 | 205 | 1441 | 75000 | 0 | 0.000 | 66.0 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 100 | 146 | 335 | 71.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
