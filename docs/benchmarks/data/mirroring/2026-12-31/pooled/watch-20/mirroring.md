| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 111 | 270 | 623 | 1733 | 75000 | 0 | 0.000 | 78.7 | 16.9 |
| 2 | no mirror | 114 | 221 | 547 | 3302 | 75000 | 0 | 0.000 | 82.4 | 16.5 |
| 3 | no mirror | 110 | 193 | 486 | 1543 | 75000 | 0 | 0.000 | 80.4 | 17.0 |
| 4 | no mirror | 115 | 268 | 760 | 4105 | 75000 | 0 | 0.000 | 78.0 | 16.7 |
| 5 | no mirror | 108 | 230 | 494 | 2953 | 75000 | 0 | 0.000 | 76.1 | 17.2 |
| 6 | no mirror | 108 | 217 | 451 | 2765 | 75000 | 0 | 0.000 | 74.1 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 110 | 225 | 521 | 78.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
