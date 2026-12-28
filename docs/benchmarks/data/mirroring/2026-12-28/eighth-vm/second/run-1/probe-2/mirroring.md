| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 97 | 146 | 327 | 4107 | 75000 | 0 | 0.000 | 71.6 | 17.1 |
| 2 | no mirror | 97 | 149 | 375 | 1586 | 75000 | 0 | 0.000 | 72.3 | 17.2 |
| 3 | no mirror | 97 | 139 | 208 | 4140 | 75000 | 0 | 0.000 | 74.1 | 17.3 |
| 4 | no mirror | 98 | 140 | 226 | 813 | 75000 | 0 | 0.000 | 70.9 | 17.1 |
| 5 | no mirror | 99 | 137 | 322 | 5266 | 75000 | 0 | 0.000 | 74.0 | 17.3 |
| 6 | no mirror | 95 | 136 | 236 | 2753 | 75000 | 0 | 0.000 | 70.7 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 97 | 139 | 279 | 71.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
