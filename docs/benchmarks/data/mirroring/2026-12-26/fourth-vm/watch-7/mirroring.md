| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 103 | 147 | 215 | 639 | 75000 | 0 | 0.000 | 74.4 | 16.8 |
| 2 | no mirror | 103 | 184 | 449 | 3337 | 75000 | 0 | 0.000 | 74.9 | 16.9 |
| 3 | no mirror | 102 | 154 | 349 | 2592 | 75000 | 0 | 0.000 | 74.8 | 17.3 |
| 4 | no mirror | 99 | 144 | 249 | 628 | 75000 | 0 | 0.000 | 71.9 | 17.2 |
| 5 | no mirror | 100 | 142 | 275 | 2826 | 75000 | 0 | 0.000 | 69.9 | 16.9 |
| 6 | no mirror | 106 | 343 | 1474 | 3573 | 75000 | 0 | 0.000 | 73.9 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 102 | 150 | 312 | 74.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
