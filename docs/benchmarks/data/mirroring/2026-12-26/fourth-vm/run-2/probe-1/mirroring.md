| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 104 | 153 | 446 | 2297 | 75000 | 0 | 0.000 | 76.3 | 17.1 |
| 2 | no mirror | 103 | 141 | 194 | 1433 | 75000 | 0 | 0.000 | 73.6 | 16.9 |
| 3 | no mirror | 100 | 139 | 248 | 2149 | 75000 | 0 | 0.000 | 69.5 | 16.9 |
| 4 | no mirror | 100 | 394 | 2847 | 12581 | 75000 | 0 | 0.000 | 71.6 | 17.3 |
| 5 | no mirror | 96 | 134 | 510 | 4082 | 75000 | 0 | 0.000 | 66.7 | 17.3 |
| 6 | no mirror | 100 | 139 | 237 | 4645 | 75000 | 0 | 0.000 | 72.0 | 16.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 100 | 140 | 347 | 71.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
