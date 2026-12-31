| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 108 | 287 | 1110 | 4078 | 75000 | 0 | 0.000 | 79.1 | 17.3 |
| 2 | no mirror | 107 | 234 | 1461 | 3976 | 75000 | 0 | 0.000 | 79.9 | 16.8 |
| 3 | no mirror | 108 | 191 | 427 | 1471 | 75000 | 0 | 0.000 | 79.6 | 16.5 |
| 4 | no mirror | 107 | 201 | 490 | 2882 | 75000 | 0 | 0.000 | 78.5 | 17.5 |
| 5 | no mirror | 103 | 227 | 536 | 2519 | 75000 | 0 | 0.000 | 73.6 | 16.8 |
| 6 | no mirror | 105 | 241 | 509 | 1155 | 75000 | 0 | 0.000 | 77.6 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 107 | 231 | 522 | 78.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
