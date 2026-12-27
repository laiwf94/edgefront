| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 115 | 181 | 283 | 2780 | 75000 | 0 | 0.000 | 83.7 | 16.7 |
| 2 | no mirror | 124 | 202 | 2045 | 4045 | 75000 | 0 | 0.000 | 89.6 | 17.2 |
| 3 | no mirror | 119 | 192 | 333 | 5264 | 75000 | 0 | 0.000 | 84.3 | 17.2 |
| 4 | no mirror | 114 | 158 | 298 | 2182 | 75000 | 0 | 0.000 | 82.0 | 17.1 |
| 5 | no mirror | 112 | 165 | 309 | 1884 | 75000 | 0 | 0.000 | 81.7 | 17.5 |
| 6 | no mirror | 115 | 170 | 1479 | 4217 | 75000 | 0 | 0.000 | 84.1 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 115 | 176 | 321 | 83.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
