| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 132 | 206 | 753 | 2861 | 75000 | 0 | 0.000 | 98.8 | 15.0 |
| 2 | no mirror | 139 | 233 | 1585 | 5002 | 75000 | 0 | 0.000 | 100.7 | 15.4 |
| 3 | no mirror | 127 | 226 | 1847 | 5830 | 75000 | 0 | 0.000 | 93.9 | 15.4 |
| 4 | no mirror | 124 | 212 | 839 | 2528 | 75000 | 0 | 0.000 | 91.6 | 15.6 |
| 5 | no mirror | 111 | 185 | 1237 | 4548 | 75000 | 0 | 0.000 | 83.1 | 15.7 |
| 6 | no mirror | 118 | 907 | 10748 | 23338 | 75000 | 0 | 0.000 | 88.8 | 16.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 125 | 219 | 1411 | 92.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
