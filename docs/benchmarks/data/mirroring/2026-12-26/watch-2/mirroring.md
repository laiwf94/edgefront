| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 130 | 252 | 2533 | 5287 | 75000 | 0 | 0.000 | 101.1 | 17.4 |
| 2 | no mirror | 126 | 192 | 839 | 6866 | 75000 | 0 | 0.000 | 95.9 | 16.6 |
| 3 | no mirror | 126 | 183 | 455 | 4113 | 75000 | 0 | 0.000 | 95.9 | 17.4 |
| 4 | no mirror | 122 | 186 | 516 | 3674 | 75000 | 0 | 0.000 | 94.7 | 17.2 |
| 5 | no mirror | 121 | 177 | 629 | 5981 | 75000 | 0 | 0.000 | 94.5 | 17.2 |
| 6 | no mirror | 121 | 190 | 424 | 4121 | 75000 | 0 | 0.000 | 91.7 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 124 | 188 | 572 | 95.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
