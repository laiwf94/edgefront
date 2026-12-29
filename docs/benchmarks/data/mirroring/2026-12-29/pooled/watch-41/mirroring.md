| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 215 | 841 | 3509 | 75000 | 0 | 0.000 | 90.8 | 17.2 |
| 2 | no mirror | 122 | 225 | 977 | 4058 | 75000 | 0 | 0.000 | 93.7 | 17.0 |
| 3 | no mirror | 119 | 196 | 843 | 3958 | 75000 | 0 | 0.000 | 90.8 | 17.2 |
| 4 | no mirror | 115 | 201 | 603 | 3933 | 75000 | 0 | 0.000 | 88.0 | 17.4 |
| 5 | no mirror | 121 | 256 | 2152 | 5961 | 75000 | 0 | 0.000 | 94.9 | 17.1 |
| 6 | no mirror | 114 | 177 | 1455 | 4718 | 75000 | 0 | 0.000 | 87.2 | 17.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 208 | 910 | 90.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
