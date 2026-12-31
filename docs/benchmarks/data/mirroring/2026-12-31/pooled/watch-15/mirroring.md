| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 107 | 218 | 521 | 1259 | 75000 | 0 | 0.000 | 78.9 | 16.5 |
| 2 | no mirror | 103 | 235 | 507 | 2588 | 75000 | 0 | 0.000 | 72.8 | 17.3 |
| 3 | no mirror | 106 | 190 | 379 | 4170 | 75000 | 0 | 0.000 | 77.1 | 16.7 |
| 4 | no mirror | 108 | 225 | 477 | 3939 | 75000 | 0 | 0.000 | 75.3 | 17.1 |
| 5 | no mirror | 106 | 240 | 604 | 5775 | 75000 | 0 | 0.000 | 74.3 | 17.0 |
| 6 | no mirror | 105 | 194 | 489 | 4075 | 75000 | 0 | 0.000 | 74.7 | 16.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 106 | 221 | 498 | 75.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
