| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 123 | 210 | 498 | 2430 | 75000 | 0 | 0.000 | 92.4 | 17.6 |
| 2 | no mirror | 121 | 224 | 618 | 2263 | 75000 | 0 | 0.000 | 93.5 | 17.4 |
| 3 | no mirror | 123 | 207 | 906 | 2677 | 75000 | 0 | 0.000 | 95.3 | 16.7 |
| 4 | no mirror | 124 | 225 | 662 | 4072 | 75000 | 0 | 0.000 | 96.7 | 17.4 |
| 5 | no mirror | 122 | 190 | 551 | 4004 | 75000 | 0 | 0.000 | 91.5 | 17.5 |
| 6 | no mirror | 122 | 191 | 494 | 4026 | 75000 | 0 | 0.000 | 94.0 | 17.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 122 | 209 | 585 | 93.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
