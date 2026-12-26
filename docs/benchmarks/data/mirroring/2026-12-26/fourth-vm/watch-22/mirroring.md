| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 107 | 174 | 285 | 1186 | 75000 | 0 | 0.000 | 72.8 | 17.0 |
| 2 | no mirror | 100 | 148 | 513 | 2725 | 75000 | 0 | 0.000 | 69.9 | 17.4 |
| 3 | no mirror | 99 | 171 | 333 | 1594 | 75000 | 0 | 0.000 | 69.9 | 16.5 |
| 4 | no mirror | 111 | 232 | 680 | 2419 | 75000 | 0 | 0.000 | 78.0 | 16.8 |
| 5 | no mirror | 108 | 193 | 393 | 3348 | 75000 | 0 | 0.000 | 76.4 | 16.6 |
| 6 | no mirror | 102 | 171 | 431 | 2851 | 75000 | 0 | 0.000 | 72.1 | 18.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 104 | 173 | 412 | 72.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
