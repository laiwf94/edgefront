| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 181 | 1123 | 4870 | 75000 | 0 | 0.000 | 90.1 | 17.6 |
| 2 | no mirror | 122 | 188 | 454 | 4072 | 75000 | 0 | 0.000 | 92.9 | 17.5 |
| 3 | no mirror | 122 | 190 | 513 | 2922 | 75000 | 0 | 0.000 | 93.6 | 17.8 |
| 4 | no mirror | 118 | 169 | 368 | 1226 | 75000 | 0 | 0.000 | 92.7 | 17.3 |
| 5 | no mirror | 121 | 185 | 633 | 3211 | 75000 | 0 | 0.000 | 90.0 | 17.4 |
| 6 | no mirror | 121 | 182 | 422 | 3344 | 75000 | 0 | 0.000 | 93.3 | 16.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 183 | 483 | 92.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
