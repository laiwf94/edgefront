| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 173 | 457 | 2416 | 75000 | 0 | 0.000 | 92.4 | 16.2 |
| 2 | no mirror | 120 | 183 | 511 | 4126 | 75000 | 0 | 0.000 | 90.3 | 16.8 |
| 3 | no mirror | 118 | 173 | 511 | 4180 | 75000 | 0 | 0.000 | 90.8 | 17.2 |
| 4 | no mirror | 122 | 180 | 467 | 2837 | 75000 | 0 | 0.000 | 92.0 | 16.6 |
| 5 | no mirror | 120 | 178 | 465 | 3490 | 75000 | 0 | 0.000 | 92.8 | 16.9 |
| 6 | no mirror | 120 | 220 | 571 | 1422 | 75000 | 0 | 0.000 | 88.4 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 179 | 489 | 91.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
