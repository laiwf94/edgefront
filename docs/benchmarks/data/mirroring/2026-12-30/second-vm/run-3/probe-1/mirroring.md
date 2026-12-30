| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 178 | 524 | 4038 | 75000 | 0 | 0.000 | 92.1 | 17.0 |
| 2 | no mirror | 123 | 203 | 1345 | 8559 | 75000 | 0 | 0.000 | 91.1 | 17.1 |
| 3 | no mirror | 123 | 202 | 527 | 2598 | 75000 | 0 | 0.000 | 94.1 | 17.2 |
| 4 | no mirror | 123 | 221 | 2076 | 7422 | 75000 | 0 | 0.000 | 92.7 | 17.0 |
| 5 | no mirror | 121 | 185 | 787 | 3048 | 75000 | 0 | 0.000 | 90.9 | 17.2 |
| 6 | no mirror | 119 | 213 | 603 | 4115 | 75000 | 0 | 0.000 | 90.8 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 122 | 203 | 695 | 91.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
