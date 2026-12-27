| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 92 | 130 | 216 | 1294 | 75000 | 0 | 0.000 | 70.5 | 17.4 |
| 2 | no mirror | 90 | 120 | 178 | 1839 | 75000 | 0 | 0.000 | 68.3 | 17.3 |
| 3 | no mirror | 92 | 271 | 696 | 3545 | 75000 | 0 | 0.000 | 71.2 | 17.7 |
| 4 | no mirror | 94 | 127 | 199 | 915 | 75000 | 0 | 0.000 | 70.5 | 17.4 |
| 5 | no mirror | 93 | 124 | 212 | 2001 | 75000 | 0 | 0.000 | 69.9 | 17.2 |
| 6 | no mirror | 93 | 135 | 388 | 2311 | 75000 | 0 | 0.000 | 69.6 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 92 | 128 | 214 | 70.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
