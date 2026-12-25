| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 117 | 246 | 4669 | 19809 | 75000 | 0 | 0.000 | 87.1 | 15.3 |
| 2 | no mirror | 112 | 295 | 1942 | 4292 | 75000 | 0 | 0.000 | 83.7 | 15.8 |
| 3 | no mirror | 136 | 241 | 761 | 2418 | 75000 | 0 | 0.000 | 97.3 | 15.9 |
| 4 | no mirror | 125 | 225 | 1419 | 4525 | 75000 | 0 | 0.000 | 90.5 | 15.7 |
| 5 | no mirror | 120 | 230 | 1824 | 6965 | 75000 | 0 | 0.000 | 86.1 | 15.6 |
| 6 | no mirror | 103 | 180 | 727 | 3368 | 75000 | 0 | 0.000 | 78.4 | 15.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 119 | 236 | 1622 | 86.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
