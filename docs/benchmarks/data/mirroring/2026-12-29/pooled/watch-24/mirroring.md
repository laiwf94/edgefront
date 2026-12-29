| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 177 | 504 | 4005 | 75000 | 0 | 0.000 | 92.4 | 17.0 |
| 2 | no mirror | 120 | 185 | 602 | 3138 | 75000 | 0 | 0.000 | 90.9 | 17.1 |
| 3 | no mirror | 119 | 170 | 419 | 1947 | 75000 | 0 | 0.000 | 87.9 | 17.4 |
| 4 | no mirror | 120 | 167 | 475 | 3541 | 75000 | 0 | 0.000 | 89.2 | 17.4 |
| 5 | no mirror | 119 | 183 | 357 | 1827 | 75000 | 0 | 0.000 | 90.5 | 17.3 |
| 6 | no mirror | 118 | 188 | 499 | 2899 | 75000 | 0 | 0.000 | 90.9 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 119 | 180 | 487 | 90.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
