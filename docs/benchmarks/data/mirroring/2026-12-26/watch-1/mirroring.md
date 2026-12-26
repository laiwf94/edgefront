| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 126 | 181 | 407 | 2085 | 75000 | 0 | 0.000 | 94.7 | 16.7 |
| 2 | no mirror | 121 | 180 | 1150 | 3596 | 75000 | 0 | 0.000 | 92.5 | 16.9 |
| 3 | no mirror | 121 | 183 | 379 | 2119 | 75000 | 0 | 0.000 | 93.5 | 17.5 |
| 4 | no mirror | 125 | 185 | 434 | 1048 | 75000 | 0 | 0.000 | 97.9 | 16.5 |
| 5 | no mirror | 122 | 190 | 602 | 4043 | 75000 | 0 | 0.000 | 95.1 | 17.1 |
| 6 | no mirror | 125 | 186 | 573 | 3424 | 75000 | 0 | 0.000 | 94.5 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 184 | 504 | 94.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
