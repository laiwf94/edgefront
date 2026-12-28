| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 106 | 157 | 374 | 2516 | 75000 | 0 | 0.000 | 79.2 | 17.0 |
| 2 | no mirror | 106 | 152 | 1727 | 4193 | 75000 | 0 | 0.000 | 79.9 | 17.2 |
| 3 | no mirror | 103 | 155 | 321 | 5190 | 75000 | 0 | 0.000 | 78.1 | 16.7 |
| 4 | no mirror | 105 | 148 | 624 | 2883 | 75000 | 0 | 0.000 | 81.3 | 17.5 |
| 5 | no mirror | 107 | 152 | 318 | 2336 | 75000 | 0 | 0.000 | 80.5 | 17.0 |
| 6 | no mirror | 102 | 137 | 249 | 1977 | 75000 | 0 | 0.000 | 76.8 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 106 | 152 | 347 | 79.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
