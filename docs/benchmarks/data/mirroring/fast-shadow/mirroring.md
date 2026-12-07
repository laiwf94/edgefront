| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 230 | 1710 | 5909 | 75000 | 0 | 0.000 | 85.7 | 16.3 |
| 1 | fast shadow, 10% | 112 | 221 | 2972 | 9463 | 75000 | 0 | 0.099 | 84.5 | 17.1 |
| 1 | fast shadow, 100% | 106 | 180 | 1208 | 5616 | 75000 | 0 | 1.000 | 102.4 | 20.0 |
| 2 | fast shadow, 10% | 115 | 362 | 4547 | 11366 | 75000 | 0 | 0.099 | 82.9 | 17.2 |
| 2 | fast shadow, 100% | 107 | 190 | 2413 | 7982 | 75000 | 0 | 1.000 | 97.6 | 19.9 |
| 2 | no mirror | 100 | 151 | 201 | 900 | 75000 | 0 | 0.000 | 72.0 | 16.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | p99 against the same round's baseline: median (lowest, highest) | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|
| no mirror | 108 | 191 | 955 | 78.9 | +0.00% (+0.00%, +0.00%) | +0.00% |
| fast shadow, 10% | 114 | 292 | 3759 | 83.7 | +67.94% (-4.12%, +140.00%) | +53.01% |
| fast shadow, 100% | 106 | 185 | 1810 | 100.0 | +1.99% (-21.54%, +25.51%) | -2.89% |
