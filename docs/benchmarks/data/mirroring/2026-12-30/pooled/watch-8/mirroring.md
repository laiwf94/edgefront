| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 165 | 257 | 2994 | 6022 | 75000 | 0 | 0.000 | 122.3 | 17.1 |
| 2 | no mirror | 177 | 321 | 1757 | 4936 | 75000 | 0 | 0.000 | 133.7 | 16.8 |
| 3 | no mirror | 176 | 326 | 748 | 2037 | 75000 | 0 | 0.000 | 129.7 | 17.3 |
| 4 | no mirror | 170 | 269 | 603 | 3084 | 75000 | 0 | 0.000 | 124.5 | 17.1 |
| 5 | no mirror | 180 | 327 | 1642 | 4293 | 75000 | 0 | 0.000 | 135.1 | 17.0 |
| 6 | no mirror | 174 | 257 | 550 | 3567 | 75000 | 0 | 0.000 | 132.3 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 175 | 295 | 1195 | 131.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
