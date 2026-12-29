| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 183 | 687 | 4248 | 75000 | 0 | 0.000 | 90.5 | 17.5 |
| 2 | no mirror | 120 | 190 | 501 | 3969 | 75000 | 0 | 0.000 | 91.3 | 17.5 |
| 3 | no mirror | 119 | 179 | 410 | 2793 | 75000 | 0 | 0.000 | 89.6 | 17.4 |
| 4 | no mirror | 118 | 194 | 436 | 1497 | 75000 | 0 | 0.000 | 91.3 | 17.9 |
| 5 | no mirror | 116 | 185 | 681 | 4036 | 75000 | 0 | 0.000 | 88.4 | 17.3 |
| 6 | no mirror | 121 | 194 | 456 | 5817 | 75000 | 0 | 0.000 | 93.1 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 119 | 188 | 479 | 90.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
