| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 100 | 154 | 263 | 2050 | 75000 | 0 | 0.000 | 69.7 | 16.9 |
| 2 | no mirror | 100 | 140 | 382 | 3471 | 75000 | 0 | 0.000 | 68.7 | 16.9 |
| 3 | no mirror | 98 | 142 | 520 | 4125 | 75000 | 0 | 0.000 | 68.5 | 17.4 |
| 4 | no mirror | 100 | 141 | 523 | 4177 | 75000 | 0 | 0.000 | 68.8 | 17.1 |
| 5 | no mirror | 101 | 156 | 827 | 2583 | 75000 | 0 | 0.000 | 73.9 | 17.2 |
| 6 | no mirror | 102 | 159 | 354 | 2522 | 75000 | 0 | 0.000 | 75.1 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 100 | 148 | 451 | 69.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
