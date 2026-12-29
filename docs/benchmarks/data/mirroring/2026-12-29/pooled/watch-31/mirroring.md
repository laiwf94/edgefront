| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 115 | 160 | 495 | 2294 | 75000 | 0 | 0.000 | 85.2 | 17.1 |
| 2 | no mirror | 116 | 168 | 478 | 8114 | 75000 | 0 | 0.000 | 85.9 | 17.2 |
| 3 | no mirror | 118 | 201 | 705 | 4050 | 75000 | 0 | 0.000 | 88.1 | 17.1 |
| 4 | no mirror | 115 | 176 | 415 | 2147 | 75000 | 0 | 0.000 | 87.5 | 17.0 |
| 5 | no mirror | 120 | 180 | 486 | 3236 | 75000 | 0 | 0.000 | 92.5 | 17.4 |
| 6 | no mirror | 119 | 216 | 953 | 2992 | 75000 | 0 | 0.000 | 91.5 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 117 | 178 | 491 | 87.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
