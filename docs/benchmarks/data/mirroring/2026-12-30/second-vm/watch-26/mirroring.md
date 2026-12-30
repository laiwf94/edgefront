| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 118 | 206 | 2384 | 5224 | 75000 | 0 | 0.000 | 89.1 | 17.2 |
| 2 | no mirror | 122 | 185 | 920 | 5561 | 75000 | 0 | 0.000 | 89.9 | 16.7 |
| 3 | no mirror | 117 | 169 | 359 | 3109 | 75000 | 0 | 0.000 | 87.5 | 17.3 |
| 4 | no mirror | 124 | 186 | 480 | 5028 | 75000 | 0 | 0.000 | 92.4 | 17.0 |
| 5 | no mirror | 125 | 190 | 778 | 4065 | 75000 | 0 | 0.000 | 94.5 | 17.1 |
| 6 | no mirror | 120 | 171 | 318 | 1052 | 75000 | 0 | 0.000 | 88.5 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 185 | 629 | 89.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
