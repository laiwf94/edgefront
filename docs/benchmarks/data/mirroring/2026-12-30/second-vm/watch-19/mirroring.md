| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 130 | 311 | 2320 | 5291 | 75000 | 0 | 0.000 | 101.5 | 17.5 |
| 2 | no mirror | 129 | 242 | 908 | 3903 | 75000 | 0 | 0.000 | 98.7 | 17.9 |
| 3 | no mirror | 135 | 257 | 799 | 3524 | 75000 | 0 | 0.000 | 102.0 | 17.4 |
| 4 | no mirror | 126 | 209 | 924 | 6419 | 75000 | 0 | 0.000 | 97.7 | 16.9 |
| 5 | no mirror | 134 | 256 | 878 | 2666 | 75000 | 0 | 0.000 | 99.9 | 17.3 |
| 6 | no mirror | 131 | 288 | 814 | 3827 | 75000 | 0 | 0.000 | 101.3 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 130 | 257 | 893 | 100.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
