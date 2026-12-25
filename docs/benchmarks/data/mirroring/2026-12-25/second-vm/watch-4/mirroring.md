| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 121 | 353 | 2374 | 7316 | 75000 | 0 | 0.000 | 90.0 | 15.6 |
| 2 | no mirror | 112 | 230 | 1543 | 4914 | 75000 | 0 | 0.000 | 84.0 | 15.3 |
| 3 | no mirror | 118 | 270 | 2169 | 4496 | 75000 | 0 | 0.000 | 86.8 | 15.4 |
| 4 | no mirror | 118 | 204 | 1066 | 4957 | 75000 | 0 | 0.000 | 86.4 | 15.6 |
| 5 | no mirror | 107 | 384 | 2951 | 7594 | 75000 | 0 | 0.000 | 82.8 | 16.0 |
| 6 | no mirror | 113 | 274 | 2095 | 6613 | 75000 | 0 | 0.000 | 84.9 | 15.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 115 | 272 | 2132 | 85.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
