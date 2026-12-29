| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 164 | 379 | 3308 | 75000 | 0 | 0.000 | 89.2 | 17.3 |
| 2 | no mirror | 110 | 158 | 458 | 4201 | 75000 | 0 | 0.000 | 83.5 | 17.2 |
| 3 | no mirror | 110 | 205 | 1519 | 5032 | 75000 | 0 | 0.000 | 83.1 | 17.9 |
| 4 | no mirror | 114 | 172 | 556 | 1962 | 75000 | 0 | 0.000 | 87.2 | 17.5 |
| 5 | no mirror | 112 | 176 | 490 | 1193 | 75000 | 0 | 0.000 | 87.5 | 17.0 |
| 6 | no mirror | 112 | 160 | 366 | 1342 | 75000 | 0 | 0.000 | 85.9 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 112 | 168 | 474 | 86.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
