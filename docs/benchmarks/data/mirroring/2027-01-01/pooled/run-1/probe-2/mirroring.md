| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 106 | 159 | 245 | 961 | 75000 | 0 | 0.000 | 75.6 | 17.4 |
| 2 | no mirror | 106 | 152 | 219 | 1029 | 75000 | 0 | 0.000 | 73.6 | 17.4 |
| 3 | no mirror | 103 | 149 | 182 | 870 | 75000 | 0 | 0.000 | 73.1 | 17.4 |
| 4 | no mirror | 102 | 148 | 236 | 2796 | 75000 | 0 | 0.000 | 72.8 | 17.2 |
| 5 | no mirror | 102 | 149 | 175 | 560 | 75000 | 0 | 0.000 | 72.8 | 17.5 |
| 6 | no mirror | 101 | 149 | 177 | 1433 | 75000 | 0 | 0.000 | 74.0 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 103 | 149 | 200 | 73.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
