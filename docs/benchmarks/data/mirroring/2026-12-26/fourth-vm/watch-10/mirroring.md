| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 96 | 133 | 410 | 3243 | 75000 | 0 | 0.000 | 66.4 | 17.1 |
| 2 | no mirror | 101 | 153 | 515 | 2740 | 75000 | 0 | 0.000 | 69.7 | 17.7 |
| 3 | no mirror | 96 | 208 | 513 | 2729 | 75000 | 0 | 0.000 | 67.6 | 17.0 |
| 4 | no mirror | 99 | 148 | 864 | 4078 | 75000 | 0 | 0.000 | 68.4 | 16.8 |
| 5 | no mirror | 96 | 189 | 431 | 2848 | 75000 | 0 | 0.000 | 70.5 | 17.2 |
| 6 | no mirror | 97 | 172 | 332 | 1227 | 75000 | 0 | 0.000 | 67.5 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 97 | 163 | 472 | 68.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
