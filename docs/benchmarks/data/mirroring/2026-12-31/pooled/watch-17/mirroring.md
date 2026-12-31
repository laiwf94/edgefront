| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 107 | 251 | 780 | 4205 | 75000 | 0 | 0.000 | 76.0 | 16.2 |
| 2 | no mirror | 108 | 264 | 573 | 1400 | 75000 | 0 | 0.000 | 78.4 | 17.3 |
| 3 | no mirror | 109 | 233 | 758 | 4247 | 75000 | 0 | 0.000 | 80.8 | 16.5 |
| 4 | no mirror | 116 | 272 | 654 | 2342 | 75000 | 0 | 0.000 | 81.9 | 17.4 |
| 5 | no mirror | 122 | 300 | 803 | 3379 | 75000 | 0 | 0.000 | 88.7 | 16.1 |
| 6 | no mirror | 120 | 283 | 736 | 4151 | 75000 | 0 | 0.000 | 86.9 | 16.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 112 | 268 | 747 | 81.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
