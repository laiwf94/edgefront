| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 186 | 816 | 4252 | 75000 | 0 | 0.000 | 92.5 | 17.2 |
| 2 | no mirror | 120 | 184 | 499 | 4134 | 75000 | 0 | 0.000 | 92.3 | 17.5 |
| 3 | no mirror | 122 | 230 | 787 | 1774 | 75000 | 0 | 0.000 | 94.1 | 17.1 |
| 4 | no mirror | 116 | 187 | 669 | 2565 | 75000 | 0 | 0.000 | 89.7 | 16.8 |
| 5 | no mirror | 117 | 167 | 350 | 1773 | 75000 | 0 | 0.000 | 89.5 | 17.5 |
| 6 | no mirror | 118 | 172 | 490 | 4146 | 75000 | 0 | 0.000 | 90.4 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 119 | 185 | 584 | 91.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
