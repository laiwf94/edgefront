| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 102 | 225 | 548 | 4105 | 75000 | 0 | 0.000 | 77.6 | 17.2 |
| 2 | no mirror | 103 | 212 | 425 | 1001 | 75000 | 0 | 0.000 | 77.3 | 17.0 |
| 3 | no mirror | 100 | 183 | 367 | 1193 | 75000 | 0 | 0.000 | 72.8 | 17.1 |
| 4 | no mirror | 103 | 166 | 499 | 1776 | 75000 | 0 | 0.000 | 74.3 | 16.7 |
| 5 | no mirror | 102 | 286 | 658 | 4161 | 75000 | 0 | 0.000 | 76.9 | 16.9 |
| 6 | no mirror | 104 | 195 | 502 | 2064 | 75000 | 0 | 0.000 | 78.5 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 102 | 203 | 501 | 77.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
