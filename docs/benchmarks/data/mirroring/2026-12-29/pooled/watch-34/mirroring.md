| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 192 | 692 | 4223 | 75000 | 0 | 0.000 | 93.1 | 17.8 |
| 2 | no mirror | 122 | 202 | 623 | 2569 | 75000 | 0 | 0.000 | 93.1 | 16.9 |
| 3 | no mirror | 124 | 239 | 1542 | 4681 | 75000 | 0 | 0.000 | 96.8 | 17.6 |
| 4 | no mirror | 123 | 202 | 594 | 3215 | 75000 | 0 | 0.000 | 96.8 | 17.3 |
| 5 | no mirror | 125 | 222 | 784 | 4141 | 75000 | 0 | 0.000 | 97.5 | 17.7 |
| 6 | no mirror | 121 | 190 | 1179 | 5224 | 75000 | 0 | 0.000 | 94.0 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 122 | 202 | 738 | 95.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
