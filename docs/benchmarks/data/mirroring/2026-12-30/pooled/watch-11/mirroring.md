| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 164 | 248 | 411 | 4302 | 75000 | 0 | 0.000 | 122.5 | 16.5 |
| 2 | no mirror | 154 | 225 | 856 | 6130 | 75000 | 0 | 0.000 | 118.0 | 17.1 |
| 3 | no mirror | 163 | 246 | 419 | 2036 | 75000 | 0 | 0.000 | 124.5 | 17.4 |
| 4 | no mirror | 157 | 227 | 354 | 3372 | 75000 | 0 | 0.000 | 119.7 | 17.2 |
| 5 | no mirror | 158 | 227 | 445 | 5093 | 75000 | 0 | 0.000 | 121.2 | 17.4 |
| 6 | no mirror | 148 | 232 | 521 | 3154 | 75000 | 0 | 0.000 | 110.4 | 16.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 158 | 229 | 432 | 120.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
