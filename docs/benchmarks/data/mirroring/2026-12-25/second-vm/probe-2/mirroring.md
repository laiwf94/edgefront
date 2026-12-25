| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 112 | 184 | 1448 | 4069 | 75000 | 0 | 0.000 | 84.0 | 15.2 |
| 2 | no mirror | 116 | 225 | 1215 | 2959 | 75000 | 0 | 0.000 | 87.1 | 15.7 |
| 3 | no mirror | 122 | 219 | 1081 | 3808 | 75000 | 0 | 0.000 | 94.8 | 15.9 |
| 4 | no mirror | 124 | 296 | 17727 | 30735 | 75000 | 0 | 0.000 | 92.4 | 16.0 |
| 5 | no mirror | 114 | 204 | 1120 | 4187 | 75000 | 0 | 0.000 | 88.5 | 16.0 |
| 6 | no mirror | 117 | 243 | 3254 | 12535 | 75000 | 0 | 0.000 | 90.4 | 15.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 117 | 222 | 1332 | 89.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
