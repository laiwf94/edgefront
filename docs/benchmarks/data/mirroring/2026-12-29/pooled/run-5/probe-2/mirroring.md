| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 202 | 547 | 2440 | 75000 | 0 | 0.000 | 92.3 | 17.5 |
| 2 | no mirror | 132 | 499 | 1863 | 4683 | 75000 | 0 | 0.000 | 104.7 | 16.1 |
| 3 | no mirror | 131 | 626 | 3863 | 8343 | 75000 | 0 | 0.000 | 103.5 | 17.6 |
| 4 | no mirror | 138 | 538 | 6271 | 15637 | 75000 | 0 | 0.000 | 107.2 | 17.9 |
| 5 | no mirror | 128 | 440 | 1375 | 3864 | 75000 | 0 | 0.000 | 99.2 | 17.4 |
| 6 | no mirror | 134 | 591 | 12722 | 22344 | 75000 | 0 | 0.000 | 102.9 | 18.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 131 | 519 | 2863 | 103.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
