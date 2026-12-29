| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 123 | 213 | 739 | 3697 | 75000 | 0 | 0.000 | 97.1 | 16.5 |
| 2 | no mirror | 122 | 248 | 926 | 1878 | 75000 | 0 | 0.000 | 96.3 | 16.2 |
| 3 | no mirror | 122 | 207 | 594 | 3262 | 75000 | 0 | 0.000 | 94.9 | 16.9 |
| 4 | no mirror | 120 | 812 | 3938 | 5778 | 75000 | 0 | 0.000 | 93.6 | 17.3 |
| 5 | no mirror | 122 | 183 | 609 | 4207 | 75000 | 0 | 0.000 | 94.3 | 17.2 |
| 6 | no mirror | 123 | 188 | 1474 | 6223 | 75000 | 0 | 0.000 | 92.5 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 122 | 210 | 833 | 94.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
