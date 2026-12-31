| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 108 | 279 | 689 | 2068 | 75000 | 0 | 0.000 | 77.5 | 17.5 |
| 2 | no mirror | 113 | 255 | 560 | 1675 | 75000 | 0 | 0.000 | 82.3 | 16.7 |
| 3 | no mirror | 114 | 249 | 591 | 1823 | 75000 | 0 | 0.000 | 80.1 | 16.7 |
| 4 | no mirror | 112 | 249 | 566 | 2085 | 75000 | 0 | 0.000 | 79.3 | 17.4 |
| 5 | no mirror | 111 | 220 | 566 | 2050 | 75000 | 0 | 0.000 | 80.0 | 17.0 |
| 6 | no mirror | 114 | 270 | 688 | 1906 | 75000 | 0 | 0.000 | 81.2 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 112 | 252 | 579 | 80.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
