| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 124 | 192 | 460 | 3189 | 75000 | 0 | 0.000 | 95.1 | 16.7 |
| 2 | no mirror | 128 | 196 | 458 | 4393 | 75000 | 0 | 0.000 | 96.9 | 17.2 |
| 3 | no mirror | 126 | 186 | 389 | 1396 | 75000 | 0 | 0.000 | 94.8 | 17.2 |
| 4 | no mirror | 128 | 227 | 630 | 1397 | 75000 | 0 | 0.000 | 96.4 | 17.1 |
| 5 | no mirror | 125 | 184 | 298 | 1384 | 75000 | 0 | 0.000 | 93.5 | 16.4 |
| 6 | no mirror | 123 | 181 | 485 | 3877 | 75000 | 0 | 0.000 | 89.3 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 125 | 189 | 459 | 94.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
