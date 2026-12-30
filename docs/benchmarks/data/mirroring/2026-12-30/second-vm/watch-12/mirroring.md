| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 186 | 782 | 4062 | 75000 | 0 | 0.000 | 90.0 | 17.4 |
| 2 | no mirror | 124 | 193 | 839 | 4423 | 75000 | 0 | 0.000 | 94.3 | 16.9 |
| 3 | no mirror | 120 | 188 | 389 | 2340 | 75000 | 0 | 0.000 | 91.7 | 17.2 |
| 4 | no mirror | 121 | 188 | 561 | 3039 | 75000 | 0 | 0.000 | 90.0 | 17.0 |
| 5 | no mirror | 118 | 184 | 421 | 1276 | 75000 | 0 | 0.000 | 91.1 | 17.0 |
| 6 | no mirror | 119 | 185 | 444 | 1919 | 75000 | 0 | 0.000 | 90.3 | 16.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 187 | 502 | 90.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
