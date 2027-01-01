| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 176 | 251 | 1460 | 75000 | 0 | 0.000 | 86.9 | 17.6 |
| 2 | no mirror | 113 | 174 | 1425 | 10862 | 75000 | 0 | 0.000 | 85.6 | 17.7 |
| 3 | no mirror | 116 | 173 | 515 | 4138 | 75000 | 0 | 0.000 | 87.3 | 16.9 |
| 4 | no mirror | 113 | 170 | 303 | 5182 | 75000 | 0 | 0.000 | 83.1 | 17.3 |
| 5 | no mirror | 111 | 174 | 303 | 3009 | 75000 | 0 | 0.000 | 78.8 | 17.6 |
| 6 | no mirror | 112 | 176 | 401 | 5029 | 75000 | 0 | 0.000 | 82.5 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 113 | 174 | 352 | 84.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
