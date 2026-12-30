| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 125 | 223 | 1055 | 4182 | 75000 | 0 | 0.000 | 94.7 | 16.9 |
| 2 | no mirror | 122 | 200 | 338 | 1228 | 75000 | 0 | 0.000 | 92.9 | 16.9 |
| 3 | no mirror | 116 | 168 | 308 | 3712 | 75000 | 0 | 0.000 | 88.8 | 17.0 |
| 4 | no mirror | 120 | 194 | 557 | 3976 | 75000 | 0 | 0.000 | 90.3 | 16.8 |
| 5 | no mirror | 119 | 187 | 440 | 4151 | 75000 | 0 | 0.000 | 89.9 | 17.2 |
| 6 | no mirror | 121 | 176 | 361 | 2753 | 75000 | 0 | 0.000 | 91.5 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 191 | 400 | 90.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
