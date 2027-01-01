| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 101 | 147 | 256 | 910 | 75000 | 0 | 0.000 | 71.1 | 15.3 |
| 2 | no mirror | 106 | 157 | 225 | 1590 | 75000 | 0 | 0.000 | 77.6 | 15.9 |
| 3 | no mirror | 105 | 161 | 356 | 3385 | 75000 | 0 | 0.000 | 76.3 | 16.3 |
| 4 | no mirror | 107 | 165 | 316 | 1987 | 75000 | 0 | 0.000 | 78.4 | 15.7 |
| 5 | no mirror | 104 | 154 | 323 | 4020 | 75000 | 0 | 0.000 | 73.6 | 15.9 |
| 6 | no mirror | 105 | 157 | 270 | 1726 | 75000 | 0 | 0.000 | 73.3 | 16.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 105 | 157 | 293 | 74.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
