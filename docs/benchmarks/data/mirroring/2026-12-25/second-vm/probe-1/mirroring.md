| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 123 | 227 | 1272 | 3685 | 75000 | 0 | 0.000 | 94.8 | 15.7 |
| 2 | no mirror | 119 | 234 | 5079 | 12781 | 75000 | 0 | 0.000 | 88.9 | 15.8 |
| 3 | no mirror | 119 | 230 | 1055 | 3325 | 75000 | 0 | 0.000 | 89.7 | 15.3 |
| 4 | no mirror | 133 | 249 | 1437 | 3485 | 75000 | 0 | 0.000 | 96.3 | 15.1 |
| 5 | no mirror | 140 | 232 | 496 | 2413 | 75000 | 0 | 0.000 | 102.1 | 15.5 |
| 6 | no mirror | 151 | 240 | 700 | 2855 | 75000 | 0 | 0.000 | 108.1 | 15.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 128 | 233 | 1163 | 95.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
