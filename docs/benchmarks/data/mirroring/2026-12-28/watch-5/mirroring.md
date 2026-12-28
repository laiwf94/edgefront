| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 105 | 140 | 290 | 3589 | 75000 | 0 | 0.000 | 80.7 | 17.3 |
| 2 | no mirror | 106 | 344 | 2781 | 7230 | 75000 | 0 | 0.000 | 81.3 | 17.0 |
| 3 | no mirror | 104 | 154 | 298 | 4126 | 75000 | 0 | 0.000 | 80.0 | 17.1 |
| 4 | no mirror | 104 | 146 | 326 | 5007 | 75000 | 0 | 0.000 | 78.5 | 17.2 |
| 5 | no mirror | 105 | 143 | 283 | 2358 | 75000 | 0 | 0.000 | 78.3 | 17.0 |
| 6 | no mirror | 104 | 138 | 184 | 593 | 75000 | 0 | 0.000 | 79.5 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 105 | 145 | 294 | 79.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
