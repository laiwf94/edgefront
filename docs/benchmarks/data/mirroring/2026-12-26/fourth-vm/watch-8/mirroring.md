| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 102 | 176 | 510 | 2416 | 75000 | 0 | 0.000 | 71.5 | 17.4 |
| 2 | no mirror | 98 | 167 | 642 | 2719 | 75000 | 0 | 0.000 | 68.8 | 16.3 |
| 3 | no mirror | 101 | 146 | 317 | 3956 | 75000 | 0 | 0.000 | 70.3 | 17.0 |
| 4 | no mirror | 100 | 159 | 380 | 4295 | 75000 | 0 | 0.000 | 73.2 | 16.6 |
| 5 | no mirror | 104 | 223 | 1183 | 2729 | 75000 | 0 | 0.000 | 73.5 | 17.3 |
| 6 | no mirror | 101 | 150 | 241 | 647 | 75000 | 0 | 0.000 | 73.1 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 101 | 163 | 445 | 72.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
