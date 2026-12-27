| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 117 | 183 | 2990 | 6565 | 75000 | 0 | 0.000 | 85.6 | 17.3 |
| 2 | no mirror | 119 | 198 | 399 | 2739 | 75000 | 0 | 0.000 | 88.0 | 17.4 |
| 3 | no mirror | 127 | 184 | 356 | 3624 | 75000 | 0 | 0.000 | 90.8 | 17.5 |
| 4 | no mirror | 127 | 184 | 316 | 3510 | 75000 | 0 | 0.000 | 91.2 | 17.0 |
| 5 | no mirror | 123 | 177 | 277 | 936 | 75000 | 0 | 0.000 | 87.6 | 17.1 |
| 6 | no mirror | 121 | 180 | 340 | 4766 | 75000 | 0 | 0.000 | 84.9 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 122 | 183 | 348 | 87.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
