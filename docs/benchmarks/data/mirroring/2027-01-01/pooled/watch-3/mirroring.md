| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 108 | 169 | 216 | 845 | 75000 | 0 | 0.000 | 78.9 | 17.4 |
| 2 | no mirror | 116 | 184 | 293 | 856 | 75000 | 0 | 0.000 | 81.3 | 17.5 |
| 3 | no mirror | 117 | 177 | 401 | 4254 | 75000 | 0 | 0.000 | 85.7 | 17.0 |
| 4 | no mirror | 106 | 161 | 617 | 3831 | 75000 | 0 | 0.000 | 74.7 | 17.7 |
| 5 | no mirror | 111 | 167 | 236 | 1761 | 75000 | 0 | 0.000 | 79.7 | 17.5 |
| 6 | no mirror | 124 | 188 | 303 | 4073 | 75000 | 0 | 0.000 | 87.7 | 17.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 114 | 173 | 298 | 80.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
