| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 111 | 270 | 1666 | 6864 | 75000 | 0 | 0.000 | 79.3 | 14.8 |
| 2 | no mirror | 119 | 216 | 1570 | 3378 | 75000 | 0 | 0.000 | 85.6 | 16.1 |
| 3 | no mirror | 118 | 305 | 2511 | 9760 | 75000 | 0 | 0.000 | 84.3 | 16.0 |
| 4 | no mirror | 109 | 299 | 1870 | 3870 | 75000 | 0 | 0.000 | 79.3 | 16.0 |
| 5 | no mirror | 122 | 550 | 3269 | 8790 | 75000 | 0 | 0.000 | 86.3 | 15.8 |
| 6 | no mirror | 120 | 426 | 2865 | 11790 | 75000 | 0 | 0.000 | 86.9 | 16.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 118 | 302 | 2190 | 84.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
