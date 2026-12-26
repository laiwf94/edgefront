| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 130 | 196 | 543 | 4808 | 75000 | 0 | 0.000 | 100.3 | 15.8 |
| 2 | no mirror | 131 | 191 | 741 | 2643 | 75000 | 0 | 0.000 | 102.0 | 16.0 |
| 3 | no mirror | 122 | 171 | 269 | 1050 | 75000 | 0 | 0.000 | 92.9 | 15.8 |
| 4 | no mirror | 123 | 184 | 424 | 2380 | 75000 | 0 | 0.000 | 94.1 | 15.6 |
| 5 | no mirror | 125 | 186 | 429 | 2769 | 75000 | 0 | 0.000 | 95.3 | 15.6 |
| 6 | no mirror | 123 | 396 | 6197 | 10833 | 75000 | 0 | 0.000 | 93.6 | 16.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 124 | 189 | 486 | 94.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
