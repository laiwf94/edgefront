| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 109 | 168 | 294 | 1573 | 75000 | 0 | 0.000 | 74.5 | 17.3 |
| 2 | no mirror | 105 | 168 | 414 | 2872 | 75000 | 0 | 0.000 | 76.5 | 16.9 |
| 3 | no mirror | 102 | 160 | 348 | 1465 | 75000 | 0 | 0.000 | 75.1 | 16.9 |
| 4 | no mirror | 106 | 142 | 284 | 1627 | 75000 | 0 | 0.000 | 71.7 | 16.6 |
| 5 | no mirror | 102 | 155 | 251 | 3074 | 75000 | 0 | 0.000 | 69.3 | 17.4 |
| 6 | no mirror | 100 | 139 | 235 | 1230 | 75000 | 0 | 0.000 | 69.6 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 104 | 157 | 289 | 73.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
