| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 98 | 236 | 571 | 1284 | 75000 | 0 | 0.000 | 71.3 | 17.0 |
| 2 | no mirror | 105 | 204 | 509 | 1066 | 75000 | 0 | 0.000 | 74.4 | 16.4 |
| 3 | no mirror | 103 | 227 | 481 | 1496 | 75000 | 0 | 0.000 | 78.9 | 17.3 |
| 4 | no mirror | 101 | 269 | 740 | 3908 | 75000 | 0 | 0.000 | 75.5 | 17.1 |
| 5 | no mirror | 106 | 314 | 661 | 1804 | 75000 | 0 | 0.000 | 80.9 | 17.4 |
| 6 | no mirror | 102 | 225 | 500 | 1797 | 75000 | 0 | 0.000 | 74.8 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 103 | 232 | 540 | 75.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
