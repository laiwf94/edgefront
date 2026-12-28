| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 99 | 133 | 996 | 5025 | 75000 | 0 | 0.000 | 72.9 | 17.2 |
| 2 | no mirror | 100 | 149 | 200 | 2055 | 75000 | 0 | 0.000 | 74.7 | 17.1 |
| 3 | no mirror | 104 | 178 | 421 | 2899 | 75000 | 0 | 0.000 | 81.3 | 17.3 |
| 4 | no mirror | 101 | 141 | 207 | 503 | 75000 | 0 | 0.000 | 74.3 | 17.3 |
| 5 | no mirror | 98 | 126 | 214 | 3583 | 75000 | 0 | 0.000 | 71.5 | 17.1 |
| 6 | no mirror | 100 | 145 | 889 | 5115 | 75000 | 0 | 0.000 | 73.6 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 100 | 143 | 318 | 73.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
