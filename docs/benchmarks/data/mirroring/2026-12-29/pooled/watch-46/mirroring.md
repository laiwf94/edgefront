| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 138 | 638 | 3377 | 9895 | 75000 | 0 | 0.000 | 105.1 | 17.4 |
| 2 | no mirror | 140 | 468 | 6816 | 17732 | 75000 | 0 | 0.000 | 108.5 | 17.4 |
| 3 | no mirror | 136 | 421 | 14369 | 26400 | 75000 | 0 | 0.000 | 104.3 | 17.6 |
| 4 | no mirror | 129 | 387 | 2951 | 11723 | 75000 | 0 | 0.000 | 100.1 | 17.5 |
| 5 | no mirror | 129 | 236 | 634 | 13091 | 75000 | 0 | 0.000 | 100.7 | 17.3 |
| 6 | no mirror | 121 | 195 | 673 | 3278 | 75000 | 0 | 0.000 | 92.1 | 16.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 133 | 404 | 3164 | 102.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
