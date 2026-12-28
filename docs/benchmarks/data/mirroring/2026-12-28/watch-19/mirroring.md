| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 99 | 176 | 358 | 940 | 75000 | 0 | 0.000 | 74.4 | 17.6 |
| 2 | no mirror | 97 | 141 | 304 | 2425 | 75000 | 0 | 0.000 | 70.3 | 17.2 |
| 3 | no mirror | 102 | 141 | 246 | 2557 | 75000 | 0 | 0.000 | 75.1 | 17.2 |
| 4 | no mirror | 101 | 139 | 225 | 1531 | 75000 | 0 | 0.000 | 73.6 | 17.0 |
| 5 | no mirror | 104 | 147 | 270 | 4044 | 75000 | 0 | 0.000 | 78.5 | 17.3 |
| 6 | no mirror | 101 | 141 | 221 | 1729 | 75000 | 0 | 0.000 | 74.7 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 101 | 141 | 258 | 74.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
