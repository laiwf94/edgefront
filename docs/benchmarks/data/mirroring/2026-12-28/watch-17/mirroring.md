| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 103 | 140 | 259 | 3807 | 75000 | 0 | 0.000 | 77.5 | 17.2 |
| 2 | no mirror | 99 | 145 | 2142 | 5576 | 75000 | 0 | 0.000 | 72.9 | 17.4 |
| 3 | no mirror | 104 | 143 | 259 | 4148 | 75000 | 0 | 0.000 | 77.1 | 17.4 |
| 4 | no mirror | 101 | 138 | 191 | 2434 | 75000 | 0 | 0.000 | 75.6 | 16.2 |
| 5 | no mirror | 100 | 141 | 264 | 2867 | 75000 | 0 | 0.000 | 73.3 | 16.9 |
| 6 | no mirror | 103 | 142 | 258 | 4090 | 75000 | 0 | 0.000 | 74.3 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 102 | 142 | 259 | 74.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
