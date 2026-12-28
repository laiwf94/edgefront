| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 96 | 135 | 802 | 5137 | 75000 | 0 | 0.000 | 73.7 | 17.2 |
| 2 | no mirror | 99 | 132 | 179 | 648 | 75000 | 0 | 0.000 | 75.6 | 17.6 |
| 3 | no mirror | 96 | 139 | 233 | 3863 | 75000 | 0 | 0.000 | 73.7 | 17.4 |
| 4 | no mirror | 97 | 134 | 242 | 4025 | 75000 | 0 | 0.000 | 74.8 | 17.6 |
| 5 | no mirror | 96 | 131 | 182 | 3979 | 75000 | 0 | 0.000 | 72.4 | 17.4 |
| 6 | no mirror | 98 | 131 | 200 | 2231 | 75000 | 0 | 0.000 | 74.4 | 16.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 97 | 133 | 217 | 74.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
