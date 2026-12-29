| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 121 | 214 | 2906 | 7500 | 75000 | 0 | 0.000 | 92.9 | 17.6 |
| 2 | no mirror | 122 | 200 | 863 | 6540 | 75000 | 0 | 0.000 | 93.9 | 16.6 |
| 3 | no mirror | 116 | 180 | 818 | 5008 | 75000 | 0 | 0.000 | 87.9 | 17.0 |
| 4 | no mirror | 118 | 203 | 524 | 3638 | 75000 | 0 | 0.000 | 89.6 | 17.2 |
| 5 | no mirror | 116 | 178 | 391 | 2581 | 75000 | 0 | 0.000 | 89.3 | 17.5 |
| 6 | no mirror | 121 | 205 | 1369 | 7633 | 75000 | 0 | 0.000 | 92.7 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 119 | 201 | 841 | 91.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
