| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 128 | 186 | 858 | 4285 | 75000 | 0 | 0.000 | 95.7 | 16.7 |
| 2 | no mirror | 122 | 187 | 486 | 5456 | 75000 | 0 | 0.000 | 85.6 | 17.3 |
| 3 | no mirror | 120 | 170 | 410 | 2095 | 75000 | 0 | 0.000 | 87.7 | 17.3 |
| 4 | no mirror | 116 | 181 | 1247 | 10129 | 75000 | 0 | 0.000 | 86.4 | 17.6 |
| 5 | no mirror | 120 | 217 | 354 | 2102 | 75000 | 0 | 0.000 | 89.6 | 17.0 |
| 6 | no mirror | 122 | 176 | 294 | 1136 | 75000 | 0 | 0.000 | 88.1 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 184 | 448 | 87.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
