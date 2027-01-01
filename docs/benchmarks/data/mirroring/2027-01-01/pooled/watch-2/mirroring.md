| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 105 | 155 | 268 | 1049 | 75000 | 0 | 0.000 | 76.1 | 17.6 |
| 2 | no mirror | 104 | 164 | 259 | 812 | 75000 | 0 | 0.000 | 73.9 | 17.4 |
| 3 | no mirror | 102 | 156 | 206 | 869 | 75000 | 0 | 0.000 | 74.7 | 17.3 |
| 4 | no mirror | 108 | 170 | 289 | 1894 | 75000 | 0 | 0.000 | 79.7 | 17.2 |
| 5 | no mirror | 107 | 162 | 312 | 3926 | 75000 | 0 | 0.000 | 76.5 | 17.5 |
| 6 | no mirror | 107 | 161 | 1508 | 4513 | 75000 | 0 | 0.000 | 78.3 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 106 | 161 | 278 | 76.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
