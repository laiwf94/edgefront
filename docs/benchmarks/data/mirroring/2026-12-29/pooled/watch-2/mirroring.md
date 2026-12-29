| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 188 | 447 | 2109 | 75000 | 0 | 0.000 | 91.6 | 17.3 |
| 2 | no mirror | 121 | 197 | 705 | 2991 | 75000 | 0 | 0.000 | 91.3 | 16.5 |
| 3 | no mirror | 123 | 201 | 476 | 2489 | 75000 | 0 | 0.000 | 96.3 | 17.7 |
| 4 | no mirror | 121 | 251 | 33948 | 46025 | 75000 | 0 | 0.000 | 93.9 | 17.9 |
| 5 | no mirror | 123 | 182 | 387 | 2685 | 75000 | 0 | 0.000 | 94.9 | 17.3 |
| 6 | no mirror | 126 | 215 | 628 | 2748 | 75000 | 0 | 0.000 | 96.7 | 16.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 122 | 199 | 552 | 94.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
