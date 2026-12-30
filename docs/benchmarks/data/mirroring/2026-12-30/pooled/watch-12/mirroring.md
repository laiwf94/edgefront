| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 152 | 253 | 2114 | 6360 | 75000 | 0 | 0.000 | 112.4 | 17.2 |
| 2 | no mirror | 147 | 225 | 375 | 4055 | 75000 | 0 | 0.000 | 112.7 | 17.2 |
| 3 | no mirror | 147 | 250 | 409 | 1868 | 75000 | 0 | 0.000 | 112.1 | 16.9 |
| 4 | no mirror | 147 | 228 | 764 | 3823 | 75000 | 0 | 0.000 | 110.3 | 17.1 |
| 5 | no mirror | 155 | 238 | 401 | 4144 | 75000 | 0 | 0.000 | 112.7 | 17.1 |
| 6 | no mirror | 145 | 219 | 315 | 2301 | 75000 | 0 | 0.000 | 112.0 | 16.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 147 | 233 | 405 | 112.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
