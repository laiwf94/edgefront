| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 177 | 355 | 1598 | 75000 | 0 | 0.000 | 92.7 | 17.2 |
| 2 | no mirror | 119 | 179 | 442 | 1529 | 75000 | 0 | 0.000 | 91.1 | 17.1 |
| 3 | no mirror | 122 | 180 | 487 | 4177 | 75000 | 0 | 0.000 | 93.9 | 17.3 |
| 4 | no mirror | 118 | 182 | 517 | 4086 | 75000 | 0 | 0.000 | 90.1 | 18.0 |
| 5 | no mirror | 121 | 192 | 487 | 3659 | 75000 | 0 | 0.000 | 93.6 | 17.4 |
| 6 | no mirror | 119 | 225 | 600 | 2351 | 75000 | 0 | 0.000 | 90.8 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 181 | 487 | 91.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
