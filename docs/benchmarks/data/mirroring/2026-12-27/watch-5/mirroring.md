| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 118 | 180 | 388 | 4110 | 75000 | 0 | 0.000 | 82.8 | 17.3 |
| 2 | no mirror | 113 | 160 | 222 | 1129 | 75000 | 0 | 0.000 | 81.2 | 16.9 |
| 3 | no mirror | 109 | 148 | 382 | 4155 | 75000 | 0 | 0.000 | 77.6 | 17.2 |
| 4 | no mirror | 129 | 190 | 377 | 2202 | 75000 | 0 | 0.000 | 94.4 | 17.4 |
| 5 | no mirror | 121 | 176 | 391 | 2990 | 75000 | 0 | 0.000 | 89.1 | 16.8 |
| 6 | no mirror | 117 | 156 | 255 | 1824 | 75000 | 0 | 0.000 | 84.1 | 17.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 118 | 168 | 380 | 83.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
