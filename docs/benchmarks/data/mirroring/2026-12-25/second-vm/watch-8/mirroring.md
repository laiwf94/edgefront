| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 118 | 545 | 4415 | 11000 | 75000 | 0 | 0.000 | 88.7 | 15.5 |
| 2 | no mirror | 124 | 414 | 2279 | 5693 | 75000 | 0 | 0.000 | 94.7 | 16.1 |
| 3 | no mirror | 123 | 492 | 2367 | 6721 | 75000 | 0 | 0.000 | 94.9 | 15.3 |
| 4 | no mirror | 137 | 523 | 2513 | 6641 | 75000 | 0 | 0.000 | 98.4 | 15.8 |
| 5 | no mirror | 116 | 305 | 1312 | 2928 | 75000 | 0 | 0.000 | 89.1 | 15.7 |
| 6 | no mirror | 134 | 788 | 4301 | 8837 | 75000 | 0 | 0.000 | 99.5 | 15.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 124 | 507 | 2440 | 94.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
