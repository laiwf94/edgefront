| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 109 | 241 | 659 | 2422 | 75000 | 0 | 0.000 | 75.7 | 17.0 |
| 2 | no mirror | 105 | 248 | 802 | 3802 | 75000 | 0 | 0.000 | 75.5 | 17.0 |
| 3 | no mirror | 105 | 272 | 593 | 1105 | 75000 | 0 | 0.000 | 77.5 | 16.3 |
| 4 | no mirror | 113 | 218 | 585 | 4119 | 75000 | 0 | 0.000 | 79.5 | 16.9 |
| 5 | no mirror | 109 | 253 | 752 | 4205 | 75000 | 0 | 0.000 | 79.5 | 17.1 |
| 6 | no mirror | 105 | 255 | 533 | 4713 | 75000 | 0 | 0.000 | 74.5 | 16.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 107 | 251 | 626 | 76.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
