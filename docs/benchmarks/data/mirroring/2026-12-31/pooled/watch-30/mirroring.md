| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 106 | 239 | 574 | 1508 | 75000 | 0 | 0.000 | 76.8 | 16.9 |
| 2 | no mirror | 106 | 175 | 503 | 2447 | 75000 | 0 | 0.000 | 75.3 | 16.7 |
| 3 | no mirror | 115 | 238 | 1488 | 5695 | 75000 | 0 | 0.000 | 83.5 | 16.6 |
| 4 | no mirror | 106 | 238 | 514 | 1243 | 75000 | 0 | 0.000 | 76.0 | 17.0 |
| 5 | no mirror | 105 | 171 | 318 | 1496 | 75000 | 0 | 0.000 | 76.7 | 16.9 |
| 6 | no mirror | 104 | 193 | 485 | 2942 | 75000 | 0 | 0.000 | 75.7 | 16.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 106 | 215 | 508 | 76.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
