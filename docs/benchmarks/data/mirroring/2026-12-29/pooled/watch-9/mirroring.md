| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 115 | 173 | 499 | 2252 | 75000 | 0 | 0.000 | 87.9 | 16.9 |
| 2 | no mirror | 116 | 166 | 313 | 1235 | 75000 | 0 | 0.000 | 87.9 | 17.2 |
| 3 | no mirror | 114 | 170 | 905 | 4191 | 75000 | 0 | 0.000 | 86.8 | 17.5 |
| 4 | no mirror | 120 | 719 | 8569 | 16919 | 75000 | 0 | 0.000 | 90.5 | 17.8 |
| 5 | no mirror | 117 | 190 | 1129 | 5170 | 75000 | 0 | 0.000 | 89.1 | 17.2 |
| 6 | no mirror | 115 | 210 | 4076 | 11681 | 75000 | 0 | 0.000 | 88.0 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 182 | 1017 | 87.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
