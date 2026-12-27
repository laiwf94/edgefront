| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 91 | 119 | 183 | 3166 | 75000 | 0 | 0.000 | 68.9 | 17.4 |
| 2 | no mirror | 93 | 127 | 185 | 1011 | 75000 | 0 | 0.000 | 70.3 | 17.5 |
| 3 | no mirror | 94 | 129 | 227 | 806 | 75000 | 0 | 0.000 | 72.3 | 17.3 |
| 4 | no mirror | 93 | 127 | 223 | 4411 | 75000 | 0 | 0.000 | 72.3 | 16.7 |
| 5 | no mirror | 94 | 136 | 227 | 2907 | 75000 | 0 | 0.000 | 73.3 | 16.8 |
| 6 | no mirror | 94 | 140 | 961 | 4544 | 75000 | 0 | 0.000 | 71.3 | 18.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 93 | 128 | 225 | 71.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
