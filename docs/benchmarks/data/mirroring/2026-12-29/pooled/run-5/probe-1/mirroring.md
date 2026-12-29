| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 117 | 173 | 559 | 3859 | 75000 | 0 | 0.000 | 88.8 | 17.5 |
| 2 | no mirror | 119 | 179 | 525 | 3781 | 75000 | 0 | 0.000 | 90.0 | 16.9 |
| 3 | no mirror | 116 | 175 | 465 | 1998 | 75000 | 0 | 0.000 | 89.1 | 17.2 |
| 4 | no mirror | 112 | 166 | 333 | 868 | 75000 | 0 | 0.000 | 86.8 | 17.8 |
| 5 | no mirror | 115 | 180 | 741 | 2329 | 75000 | 0 | 0.000 | 86.4 | 17.1 |
| 6 | no mirror | 118 | 182 | 861 | 2637 | 75000 | 0 | 0.000 | 90.7 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 177 | 542 | 88.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
