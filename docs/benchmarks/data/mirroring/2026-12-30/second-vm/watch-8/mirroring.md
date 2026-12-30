| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 121 | 193 | 437 | 2189 | 75000 | 0 | 0.000 | 91.3 | 17.0 |
| 2 | no mirror | 122 | 187 | 387 | 1600 | 75000 | 0 | 0.000 | 92.8 | 16.6 |
| 3 | no mirror | 126 | 198 | 552 | 4052 | 75000 | 0 | 0.000 | 93.2 | 17.2 |
| 4 | no mirror | 122 | 194 | 757 | 4517 | 75000 | 0 | 0.000 | 90.7 | 17.3 |
| 5 | no mirror | 120 | 182 | 448 | 2140 | 75000 | 0 | 0.000 | 90.0 | 17.0 |
| 6 | no mirror | 124 | 554 | 3953 | 10669 | 75000 | 0 | 0.000 | 96.9 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 122 | 193 | 500 | 92.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
