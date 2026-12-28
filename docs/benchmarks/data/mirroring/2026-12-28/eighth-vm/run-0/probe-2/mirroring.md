| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 100 | 155 | 272 | 2674 | 75000 | 0 | 0.000 | 77.2 | 17.2 |
| 2 | no mirror | 100 | 161 | 516 | 3996 | 75000 | 0 | 0.000 | 76.7 | 17.8 |
| 3 | no mirror | 94 | 129 | 256 | 2053 | 75000 | 0 | 0.000 | 72.4 | 16.8 |
| 4 | no mirror | 97 | 137 | 210 | 1619 | 75000 | 0 | 0.000 | 74.4 | 17.1 |
| 5 | no mirror | 96 | 132 | 209 | 1431 | 75000 | 0 | 0.000 | 72.8 | 17.4 |
| 6 | no mirror | 97 | 132 | 273 | 3817 | 75000 | 0 | 0.000 | 73.9 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 97 | 134 | 264 | 74.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
