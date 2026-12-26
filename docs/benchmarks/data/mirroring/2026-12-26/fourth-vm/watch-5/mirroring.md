| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 96 | 137 | 291 | 2010 | 75000 | 0 | 0.000 | 66.8 | 17.0 |
| 2 | no mirror | 96 | 129 | 215 | 1751 | 75000 | 0 | 0.000 | 68.7 | 17.2 |
| 3 | no mirror | 106 | 139 | 186 | 639 | 75000 | 0 | 0.000 | 70.8 | 17.2 |
| 4 | no mirror | 97 | 131 | 543 | 2602 | 75000 | 0 | 0.000 | 70.0 | 16.8 |
| 5 | no mirror | 97 | 161 | 527 | 2659 | 75000 | 0 | 0.000 | 68.3 | 17.0 |
| 6 | no mirror | 102 | 145 | 426 | 1512 | 75000 | 0 | 0.000 | 70.8 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 97 | 138 | 358 | 69.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
