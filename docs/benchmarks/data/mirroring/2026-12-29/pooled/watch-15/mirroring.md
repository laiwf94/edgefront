| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 118 | 171 | 1190 | 4947 | 75000 | 0 | 0.000 | 89.7 | 17.2 |
| 2 | no mirror | 121 | 169 | 344 | 3154 | 75000 | 0 | 0.000 | 90.5 | 16.4 |
| 3 | no mirror | 123 | 201 | 470 | 2984 | 75000 | 0 | 0.000 | 95.5 | 17.2 |
| 4 | no mirror | 121 | 185 | 653 | 2585 | 75000 | 0 | 0.000 | 93.6 | 16.6 |
| 5 | no mirror | 122 | 193 | 438 | 4060 | 75000 | 0 | 0.000 | 95.5 | 17.1 |
| 6 | no mirror | 120 | 195 | 375 | 1174 | 75000 | 0 | 0.000 | 92.3 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 189 | 454 | 92.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
