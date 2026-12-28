| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 104 | 153 | 259 | 3604 | 75000 | 0 | 0.000 | 77.6 | 17.4 |
| 2 | no mirror | 105 | 151 | 333 | 2107 | 75000 | 0 | 0.000 | 77.9 | 17.1 |
| 3 | no mirror | 108 | 186 | 574 | 2052 | 75000 | 0 | 0.000 | 83.2 | 17.1 |
| 4 | no mirror | 104 | 150 | 227 | 2357 | 75000 | 0 | 0.000 | 78.1 | 17.5 |
| 5 | no mirror | 103 | 144 | 343 | 4283 | 75000 | 0 | 0.000 | 78.1 | 17.4 |
| 6 | no mirror | 108 | 179 | 724 | 4367 | 75000 | 0 | 0.000 | 82.9 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 105 | 152 | 338 | 78.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
