| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 130 | 234 | 1027 | 5623 | 75000 | 0 | 0.000 | 96.5 | 16.8 |
| 2 | no mirror | 126 | 519 | 52036 | 63966 | 75000 | 0 | 0.000 | 96.4 | 17.7 |
| 3 | no mirror | 125 | 202 | 749 | 3133 | 75000 | 0 | 0.000 | 94.0 | 16.3 |
| 4 | no mirror | 116 | 169 | 369 | 1915 | 75000 | 0 | 0.000 | 89.7 | 17.7 |
| 5 | no mirror | 123 | 179 | 504 | 4172 | 75000 | 0 | 0.000 | 93.3 | 16.9 |
| 6 | no mirror | 124 | 178 | 319 | 1432 | 75000 | 0 | 0.000 | 94.3 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 125 | 191 | 627 | 94.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
