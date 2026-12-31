| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 111 | 234 | 582 | 2741 | 75000 | 0 | 0.000 | 79.9 | 16.8 |
| 2 | no mirror | 119 | 206 | 476 | 4149 | 75000 | 0 | 0.000 | 85.7 | 17.1 |
| 3 | no mirror | 115 | 291 | 639 | 2500 | 75000 | 0 | 0.000 | 82.1 | 17.0 |
| 4 | no mirror | 112 | 193 | 430 | 1189 | 75000 | 0 | 0.000 | 78.4 | 16.6 |
| 5 | no mirror | 114 | 254 | 570 | 1096 | 75000 | 0 | 0.000 | 83.1 | 16.6 |
| 6 | no mirror | 111 | 305 | 746 | 1950 | 75000 | 0 | 0.000 | 79.6 | 16.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 113 | 244 | 576 | 81.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
