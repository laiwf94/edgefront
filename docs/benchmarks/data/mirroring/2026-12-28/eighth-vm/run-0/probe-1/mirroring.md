| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 91 | 124 | 201 | 4126 | 75000 | 0 | 0.000 | 67.2 | 16.8 |
| 2 | no mirror | 94 | 141 | 227 | 842 | 75000 | 0 | 0.000 | 70.4 | 17.6 |
| 3 | no mirror | 97 | 130 | 194 | 1905 | 75000 | 0 | 0.000 | 71.9 | 17.3 |
| 4 | no mirror | 95 | 133 | 192 | 4063 | 75000 | 0 | 0.000 | 70.7 | 17.3 |
| 5 | no mirror | 94 | 129 | 189 | 1343 | 75000 | 0 | 0.000 | 69.1 | 17.0 |
| 6 | no mirror | 92 | 130 | 178 | 702 | 75000 | 0 | 0.000 | 68.4 | 16.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 94 | 130 | 193 | 69.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
