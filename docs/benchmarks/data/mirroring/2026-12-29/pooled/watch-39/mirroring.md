| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 110 | 173 | 489 | 1811 | 75000 | 0 | 0.000 | 86.0 | 17.1 |
| 2 | no mirror | 111 | 165 | 420 | 4215 | 75000 | 0 | 0.000 | 86.5 | 16.7 |
| 3 | no mirror | 117 | 183 | 738 | 2703 | 75000 | 0 | 0.000 | 87.2 | 17.3 |
| 4 | no mirror | 113 | 176 | 539 | 1489 | 75000 | 0 | 0.000 | 85.6 | 17.4 |
| 5 | no mirror | 115 | 168 | 653 | 5243 | 75000 | 0 | 0.000 | 89.9 | 17.1 |
| 6 | no mirror | 115 | 312 | 855 | 1209 | 75000 | 0 | 0.000 | 85.2 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 114 | 175 | 596 | 86.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
