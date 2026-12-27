| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 83 | 118 | 235 | 1469 | 75000 | 0 | 0.000 | 62.8 | 17.4 |
| 2 | no mirror | 80 | 110 | 179 | 550 | 75000 | 0 | 0.000 | 60.1 | 17.4 |
| 3 | no mirror | 80 | 111 | 151 | 1781 | 75000 | 0 | 0.000 | 60.7 | 17.9 |
| 4 | no mirror | 78 | 106 | 168 | 1014 | 75000 | 0 | 0.000 | 59.5 | 17.3 |
| 5 | no mirror | 81 | 113 | 157 | 828 | 75000 | 0 | 0.000 | 63.2 | 16.8 |
| 6 | no mirror | 83 | 140 | 240 | 1434 | 75000 | 0 | 0.000 | 62.1 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 81 | 112 | 173 | 61.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
