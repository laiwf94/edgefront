| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 108 | 185 | 1473 | 6254 | 75000 | 0 | 0.000 | 83.9 | 17.3 |
| 2 | no mirror | 108 | 154 | 296 | 2645 | 75000 | 0 | 0.000 | 82.7 | 16.5 |
| 3 | no mirror | 104 | 150 | 233 | 4227 | 75000 | 0 | 0.000 | 79.6 | 17.2 |
| 4 | no mirror | 103 | 144 | 244 | 1930 | 75000 | 0 | 0.000 | 78.1 | 16.7 |
| 5 | no mirror | 106 | 146 | 288 | 4143 | 75000 | 0 | 0.000 | 79.9 | 17.1 |
| 6 | no mirror | 100 | 134 | 264 | 3632 | 75000 | 0 | 0.000 | 75.7 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 105 | 148 | 276 | 79.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
