| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 123 | 183 | 535 | 3951 | 75000 | 0 | 0.000 | 92.5 | 17.4 |
| 2 | no mirror | 125 | 188 | 480 | 2326 | 75000 | 0 | 0.000 | 93.6 | 16.8 |
| 3 | no mirror | 119 | 176 | 570 | 4089 | 75000 | 0 | 0.000 | 89.3 | 17.4 |
| 4 | no mirror | 126 | 184 | 351 | 1287 | 75000 | 0 | 0.000 | 94.3 | 17.2 |
| 5 | no mirror | 120 | 175 | 496 | 4231 | 75000 | 0 | 0.000 | 88.3 | 17.4 |
| 6 | no mirror | 125 | 199 | 640 | 2175 | 75000 | 0 | 0.000 | 94.7 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 124 | 183 | 515 | 93.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
