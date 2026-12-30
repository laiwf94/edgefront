| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 195 | 602 | 4312 | 75000 | 0 | 0.000 | 94.3 | 17.2 |
| 2 | no mirror | 123 | 180 | 510 | 2294 | 75000 | 0 | 0.000 | 93.7 | 17.3 |
| 3 | no mirror | 121 | 174 | 335 | 1038 | 75000 | 0 | 0.000 | 88.1 | 17.0 |
| 4 | no mirror | 119 | 195 | 4016 | 9525 | 75000 | 0 | 0.000 | 91.3 | 16.9 |
| 5 | no mirror | 121 | 180 | 406 | 3714 | 75000 | 0 | 0.000 | 88.8 | 17.1 |
| 6 | no mirror | 118 | 192 | 1038 | 3657 | 75000 | 0 | 0.000 | 88.7 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 186 | 556 | 90.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
