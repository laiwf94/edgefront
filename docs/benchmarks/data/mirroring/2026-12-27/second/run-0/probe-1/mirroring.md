| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 124 | 175 | 283 | 2157 | 75000 | 0 | 0.000 | 88.1 | 17.4 |
| 2 | no mirror | 130 | 195 | 301 | 3014 | 75000 | 0 | 0.000 | 93.7 | 16.7 |
| 3 | no mirror | 124 | 182 | 268 | 4943 | 75000 | 0 | 0.000 | 90.8 | 17.1 |
| 4 | no mirror | 126 | 195 | 255 | 1017 | 75000 | 0 | 0.000 | 93.3 | 16.7 |
| 5 | no mirror | 133 | 215 | 320 | 1144 | 75000 | 0 | 0.000 | 92.9 | 17.1 |
| 6 | no mirror | 131 | 200 | 293 | 1030 | 75000 | 0 | 0.000 | 94.5 | 16.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 128 | 195 | 288 | 93.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
