| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 130 | 260 | 2380 | 4334 | 75000 | 0 | 0.000 | 98.3 | 16.9 |
| 2 | no mirror | 124 | 222 | 925 | 4227 | 75000 | 0 | 0.000 | 98.3 | 17.1 |
| 3 | no mirror | 124 | 201 | 549 | 2332 | 75000 | 0 | 0.000 | 95.1 | 17.4 |
| 4 | no mirror | 120 | 197 | 742 | 6358 | 75000 | 0 | 0.000 | 94.4 | 16.7 |
| 5 | no mirror | 118 | 204 | 813 | 5138 | 75000 | 0 | 0.000 | 91.5 | 17.6 |
| 6 | no mirror | 120 | 202 | 1787 | 9425 | 75000 | 0 | 0.000 | 89.6 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 122 | 203 | 869 | 94.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
