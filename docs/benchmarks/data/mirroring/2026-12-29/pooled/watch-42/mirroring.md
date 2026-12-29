| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 184 | 456 | 2410 | 75000 | 0 | 0.000 | 86.7 | 17.0 |
| 2 | no mirror | 113 | 172 | 545 | 1007 | 75000 | 0 | 0.000 | 84.9 | 16.8 |
| 3 | no mirror | 114 | 163 | 317 | 2623 | 75000 | 0 | 0.000 | 84.9 | 17.0 |
| 4 | no mirror | 112 | 158 | 431 | 3090 | 75000 | 0 | 0.000 | 84.0 | 17.4 |
| 5 | no mirror | 112 | 156 | 319 | 892 | 75000 | 0 | 0.000 | 85.7 | 17.2 |
| 6 | no mirror | 114 | 163 | 348 | 3973 | 75000 | 0 | 0.000 | 86.8 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 114 | 163 | 389 | 85.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
