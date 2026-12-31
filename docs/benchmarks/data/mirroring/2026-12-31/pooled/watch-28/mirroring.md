| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 117 | 221 | 511 | 3324 | 75000 | 0 | 0.000 | 85.1 | 17.2 |
| 2 | no mirror | 111 | 284 | 691 | 1638 | 75000 | 0 | 0.000 | 80.0 | 17.2 |
| 3 | no mirror | 112 | 231 | 596 | 3154 | 75000 | 0 | 0.000 | 78.4 | 16.9 |
| 4 | no mirror | 121 | 252 | 626 | 2033 | 75000 | 0 | 0.000 | 88.5 | 16.5 |
| 5 | no mirror | 123 | 271 | 1147 | 4627 | 75000 | 0 | 0.000 | 89.2 | 16.8 |
| 6 | no mirror | 115 | 276 | 701 | 1674 | 75000 | 0 | 0.000 | 82.7 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 262 | 658 | 83.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
