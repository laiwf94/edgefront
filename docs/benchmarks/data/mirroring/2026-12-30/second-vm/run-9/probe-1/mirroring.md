| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 185 | 504 | 2462 | 75000 | 0 | 0.000 | 91.7 | 17.2 |
| 2 | no mirror | 118 | 176 | 440 | 2293 | 75000 | 0 | 0.000 | 89.7 | 17.2 |
| 3 | no mirror | 117 | 175 | 499 | 2552 | 75000 | 0 | 0.000 | 87.5 | 17.5 |
| 4 | no mirror | 116 | 184 | 521 | 5303 | 75000 | 0 | 0.000 | 88.3 | 17.4 |
| 5 | no mirror | 123 | 175 | 367 | 4263 | 75000 | 0 | 0.000 | 91.1 | 16.9 |
| 6 | no mirror | 118 | 172 | 338 | 2639 | 75000 | 0 | 0.000 | 90.9 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 118 | 176 | 469 | 90.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
