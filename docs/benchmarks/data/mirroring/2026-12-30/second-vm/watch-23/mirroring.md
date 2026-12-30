| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 121 | 187 | 495 | 2847 | 75000 | 0 | 0.000 | 90.7 | 16.7 |
| 2 | no mirror | 120 | 205 | 647 | 2752 | 75000 | 0 | 0.000 | 90.4 | 17.0 |
| 3 | no mirror | 120 | 177 | 376 | 1381 | 75000 | 0 | 0.000 | 90.3 | 17.3 |
| 4 | no mirror | 122 | 180 | 629 | 4002 | 75000 | 0 | 0.000 | 91.5 | 16.9 |
| 5 | no mirror | 119 | 176 | 451 | 4227 | 75000 | 0 | 0.000 | 90.4 | 16.9 |
| 6 | no mirror | 118 | 175 | 468 | 3434 | 75000 | 0 | 0.000 | 90.3 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 178 | 482 | 90.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
