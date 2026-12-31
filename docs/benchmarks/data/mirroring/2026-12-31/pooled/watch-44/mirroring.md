| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 101 | 285 | 734 | 1679 | 75000 | 0 | 0.000 | 74.8 | 16.6 |
| 2 | no mirror | 101 | 203 | 560 | 1825 | 75000 | 0 | 0.000 | 71.6 | 17.2 |
| 3 | no mirror | 101 | 178 | 521 | 1829 | 75000 | 0 | 0.000 | 72.4 | 16.9 |
| 4 | no mirror | 99 | 232 | 603 | 2485 | 75000 | 0 | 0.000 | 72.9 | 17.0 |
| 5 | no mirror | 101 | 307 | 728 | 1396 | 75000 | 0 | 0.000 | 74.8 | 16.9 |
| 6 | no mirror | 95 | 187 | 631 | 1985 | 75000 | 0 | 0.000 | 70.1 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 101 | 218 | 617 | 72.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
