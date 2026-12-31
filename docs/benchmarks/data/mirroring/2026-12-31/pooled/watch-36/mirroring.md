| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 106 | 271 | 542 | 1953 | 75000 | 0 | 0.000 | 79.2 | 16.7 |
| 2 | no mirror | 100 | 180 | 425 | 3438 | 75000 | 0 | 0.000 | 73.2 | 17.1 |
| 3 | no mirror | 103 | 255 | 513 | 1709 | 75000 | 0 | 0.000 | 78.3 | 16.6 |
| 4 | no mirror | 100 | 145 | 302 | 701 | 75000 | 0 | 0.000 | 72.1 | 16.6 |
| 5 | no mirror | 99 | 236 | 1789 | 5076 | 75000 | 0 | 0.000 | 72.8 | 16.9 |
| 6 | no mirror | 105 | 203 | 441 | 2225 | 75000 | 0 | 0.000 | 77.2 | 16.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 102 | 220 | 477 | 75.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
