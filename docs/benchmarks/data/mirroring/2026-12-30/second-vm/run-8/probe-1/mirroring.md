| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 117 | 186 | 518 | 1948 | 75000 | 0 | 0.000 | 87.1 | 17.3 |
| 2 | no mirror | 122 | 242 | 795 | 3846 | 75000 | 0 | 0.000 | 90.9 | 17.3 |
| 3 | no mirror | 126 | 185 | 504 | 3851 | 75000 | 0 | 0.000 | 91.9 | 17.2 |
| 4 | no mirror | 125 | 214 | 973 | 3950 | 75000 | 0 | 0.000 | 93.2 | 17.2 |
| 5 | no mirror | 119 | 184 | 1867 | 4236 | 75000 | 0 | 0.000 | 88.7 | 17.3 |
| 6 | no mirror | 118 | 173 | 292 | 1482 | 75000 | 0 | 0.000 | 87.6 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 185 | 657 | 89.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
