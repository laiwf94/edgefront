| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 101 | 153 | 235 | 1413 | 75000 | 0 | 0.000 | 74.0 | 16.7 |
| 2 | no mirror | 100 | 140 | 306 | 2905 | 75000 | 0 | 0.000 | 70.0 | 17.3 |
| 3 | no mirror | 103 | 156 | 289 | 1788 | 75000 | 0 | 0.000 | 69.6 | 17.1 |
| 4 | no mirror | 99 | 137 | 274 | 1195 | 75000 | 0 | 0.000 | 69.9 | 17.6 |
| 5 | no mirror | 99 | 130 | 237 | 746 | 75000 | 0 | 0.000 | 68.7 | 17.2 |
| 6 | no mirror | 112 | 165 | 340 | 2864 | 75000 | 0 | 0.000 | 74.7 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 101 | 146 | 281 | 69.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
