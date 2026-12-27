| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 79 | 105 | 150 | 603 | 75000 | 0 | 0.000 | 59.6 | 17.6 |
| 2 | no mirror | 80 | 113 | 189 | 1272 | 75000 | 0 | 0.000 | 63.1 | 17.4 |
| 3 | no mirror | 80 | 113 | 203 | 1450 | 75000 | 0 | 0.000 | 61.2 | 17.6 |
| 4 | no mirror | 80 | 112 | 263 | 3455 | 75000 | 0 | 0.000 | 61.2 | 16.9 |
| 5 | no mirror | 79 | 113 | 183 | 595 | 75000 | 0 | 0.000 | 60.7 | 17.3 |
| 6 | no mirror | 79 | 108 | 156 | 599 | 75000 | 0 | 0.000 | 60.1 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 79 | 112 | 186 | 60.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
