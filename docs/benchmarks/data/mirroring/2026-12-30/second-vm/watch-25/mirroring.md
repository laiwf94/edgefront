| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 183 | 470 | 1498 | 75000 | 0 | 0.000 | 90.8 | 17.0 |
| 2 | no mirror | 122 | 180 | 445 | 1916 | 75000 | 0 | 0.000 | 92.0 | 16.5 |
| 3 | no mirror | 118 | 181 | 444 | 1633 | 75000 | 0 | 0.000 | 90.5 | 17.1 |
| 4 | no mirror | 119 | 181 | 596 | 4090 | 75000 | 0 | 0.000 | 88.3 | 17.1 |
| 5 | no mirror | 120 | 185 | 478 | 3059 | 75000 | 0 | 0.000 | 89.1 | 17.1 |
| 6 | no mirror | 120 | 176 | 362 | 1280 | 75000 | 0 | 0.000 | 91.2 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 181 | 458 | 90.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
