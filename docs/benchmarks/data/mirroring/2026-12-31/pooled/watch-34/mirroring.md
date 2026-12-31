| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 108 | 281 | 619 | 1610 | 75000 | 0 | 0.000 | 79.5 | 17.0 |
| 2 | no mirror | 108 | 276 | 702 | 3967 | 75000 | 0 | 0.000 | 77.1 | 17.2 |
| 3 | no mirror | 112 | 279 | 687 | 2047 | 75000 | 0 | 0.000 | 78.8 | 16.8 |
| 4 | no mirror | 107 | 247 | 639 | 1767 | 75000 | 0 | 0.000 | 73.9 | 17.1 |
| 5 | no mirror | 110 | 266 | 785 | 2368 | 75000 | 0 | 0.000 | 75.9 | 17.7 |
| 6 | no mirror | 104 | 243 | 645 | 2076 | 75000 | 0 | 0.000 | 72.3 | 16.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 108 | 271 | 666 | 76.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
