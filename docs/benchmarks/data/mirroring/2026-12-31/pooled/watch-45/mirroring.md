| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 96 | 225 | 538 | 1524 | 75000 | 0 | 0.000 | 69.9 | 16.8 |
| 2 | no mirror | 100 | 184 | 492 | 3907 | 75000 | 0 | 0.000 | 71.2 | 17.0 |
| 3 | no mirror | 99 | 183 | 477 | 1309 | 75000 | 0 | 0.000 | 71.1 | 16.5 |
| 4 | no mirror | 97 | 261 | 596 | 1531 | 75000 | 0 | 0.000 | 71.6 | 17.1 |
| 5 | no mirror | 101 | 269 | 689 | 1881 | 75000 | 0 | 0.000 | 74.7 | 17.2 |
| 6 | no mirror | 101 | 209 | 1910 | 4982 | 75000 | 0 | 0.000 | 72.0 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 99 | 217 | 567 | 71.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
