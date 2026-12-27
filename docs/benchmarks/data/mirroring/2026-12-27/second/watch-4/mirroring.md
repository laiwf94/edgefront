| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 172 | 2499 | 6080 | 75000 | 0 | 0.000 | 86.4 | 16.7 |
| 2 | no mirror | 118 | 173 | 293 | 836 | 75000 | 0 | 0.000 | 82.9 | 17.2 |
| 3 | no mirror | 123 | 179 | 353 | 1836 | 75000 | 0 | 0.000 | 89.7 | 17.3 |
| 4 | no mirror | 123 | 184 | 305 | 2003 | 75000 | 0 | 0.000 | 89.2 | 17.1 |
| 5 | no mirror | 126 | 182 | 296 | 1616 | 75000 | 0 | 0.000 | 91.1 | 17.2 |
| 6 | no mirror | 115 | 164 | 227 | 2532 | 75000 | 0 | 0.000 | 83.2 | 16.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 176 | 301 | 87.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
