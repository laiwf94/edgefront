| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 106 | 152 | 292 | 4023 | 75000 | 0 | 0.000 | 79.6 | 17.4 |
| 2 | no mirror | 104 | 156 | 358 | 2478 | 75000 | 0 | 0.000 | 79.3 | 17.4 |
| 3 | no mirror | 106 | 160 | 376 | 2089 | 75000 | 0 | 0.000 | 80.0 | 17.2 |
| 4 | no mirror | 106 | 177 | 719 | 6888 | 75000 | 0 | 0.000 | 82.9 | 17.1 |
| 5 | no mirror | 101 | 172 | 362 | 2894 | 75000 | 0 | 0.000 | 75.5 | 16.6 |
| 6 | no mirror | 102 | 135 | 199 | 1123 | 75000 | 0 | 0.000 | 75.9 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 105 | 158 | 360 | 79.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
