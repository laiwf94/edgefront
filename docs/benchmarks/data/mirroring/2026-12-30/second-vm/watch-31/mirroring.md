| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 125 | 202 | 610 | 2581 | 75000 | 0 | 0.000 | 95.7 | 16.6 |
| 2 | no mirror | 125 | 190 | 387 | 2021 | 75000 | 0 | 0.000 | 94.8 | 16.9 |
| 3 | no mirror | 125 | 194 | 562 | 2127 | 75000 | 0 | 0.000 | 94.1 | 17.2 |
| 4 | no mirror | 148 | 357 | 1233 | 4074 | 75000 | 0 | 0.000 | 111.1 | 17.2 |
| 5 | no mirror | 128 | 218 | 930 | 4010 | 75000 | 0 | 0.000 | 96.1 | 17.2 |
| 6 | no mirror | 127 | 215 | 574 | 2080 | 75000 | 0 | 0.000 | 97.3 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 126 | 209 | 592 | 95.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
