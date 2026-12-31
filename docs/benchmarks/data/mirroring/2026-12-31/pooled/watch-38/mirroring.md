| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 105 | 219 | 484 | 1570 | 75000 | 0 | 0.000 | 78.5 | 17.3 |
| 2 | no mirror | 103 | 227 | 513 | 2744 | 75000 | 0 | 0.000 | 77.1 | 16.8 |
| 3 | no mirror | 103 | 250 | 601 | 3201 | 75000 | 0 | 0.000 | 78.9 | 17.1 |
| 4 | no mirror | 108 | 262 | 580 | 1985 | 75000 | 0 | 0.000 | 80.4 | 17.3 |
| 5 | no mirror | 106 | 182 | 428 | 2619 | 75000 | 0 | 0.000 | 75.9 | 17.2 |
| 6 | no mirror | 101 | 198 | 543 | 1111 | 75000 | 0 | 0.000 | 73.6 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 104 | 223 | 528 | 77.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
