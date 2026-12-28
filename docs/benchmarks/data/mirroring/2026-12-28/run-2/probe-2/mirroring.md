| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 135 | 3719 | 31572 | 48553 | 75000 | 0 | 0.000 | 99.9 | 18.0 |
| 2 | no mirror | 111 | 196 | 1491 | 7545 | 75000 | 0 | 0.000 | 85.5 | 16.8 |
| 3 | no mirror | 105 | 158 | 272 | 1754 | 75000 | 0 | 0.000 | 77.9 | 16.9 |
| 4 | no mirror | 109 | 181 | 475 | 2354 | 75000 | 0 | 0.000 | 80.4 | 17.0 |
| 5 | no mirror | 105 | 157 | 346 | 2250 | 75000 | 0 | 0.000 | 77.7 | 17.4 |
| 6 | no mirror | 107 | 154 | 256 | 826 | 75000 | 0 | 0.000 | 81.7 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 108 | 170 | 411 | 81.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
