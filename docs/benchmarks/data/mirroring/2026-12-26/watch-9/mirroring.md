| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 127 | 211 | 922 | 4201 | 75000 | 0 | 0.000 | 98.5 | 15.2 |
| 2 | no mirror | 126 | 222 | 615 | 3859 | 75000 | 0 | 0.000 | 98.9 | 15.9 |
| 3 | no mirror | 125 | 242 | 1482 | 4543 | 75000 | 0 | 0.000 | 97.3 | 15.6 |
| 4 | no mirror | 133 | 234 | 1252 | 4912 | 75000 | 0 | 0.000 | 102.9 | 15.1 |
| 5 | no mirror | 135 | 260 | 2142 | 4222 | 75000 | 0 | 0.000 | 100.3 | 15.5 |
| 6 | no mirror | 135 | 286 | 1942 | 8278 | 75000 | 0 | 0.000 | 103.6 | 15.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 130 | 238 | 1367 | 99.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
