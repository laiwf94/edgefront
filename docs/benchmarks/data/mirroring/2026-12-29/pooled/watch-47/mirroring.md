| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 192 | 411 | 1406 | 75000 | 0 | 0.000 | 91.5 | 17.4 |
| 2 | no mirror | 124 | 185 | 502 | 4153 | 75000 | 0 | 0.000 | 95.5 | 17.4 |
| 3 | no mirror | 121 | 236 | 2357 | 8200 | 75000 | 0 | 0.000 | 92.9 | 17.5 |
| 4 | no mirror | 123 | 217 | 489 | 3721 | 75000 | 0 | 0.000 | 93.6 | 17.2 |
| 5 | no mirror | 120 | 189 | 609 | 4201 | 75000 | 0 | 0.000 | 92.5 | 17.4 |
| 6 | no mirror | 123 | 188 | 450 | 1784 | 75000 | 0 | 0.000 | 94.0 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 122 | 190 | 495 | 93.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
