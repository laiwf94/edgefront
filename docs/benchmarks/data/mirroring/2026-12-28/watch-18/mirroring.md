| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 99 | 145 | 388 | 2148 | 75000 | 0 | 0.000 | 73.7 | 17.0 |
| 2 | no mirror | 95 | 135 | 202 | 2470 | 75000 | 0 | 0.000 | 70.3 | 17.3 |
| 3 | no mirror | 97 | 141 | 260 | 1981 | 75000 | 0 | 0.000 | 71.6 | 17.3 |
| 4 | no mirror | 97 | 128 | 244 | 4137 | 75000 | 0 | 0.000 | 70.4 | 17.8 |
| 5 | no mirror | 98 | 134 | 220 | 3103 | 75000 | 0 | 0.000 | 72.5 | 17.1 |
| 6 | no mirror | 104 | 187 | 432 | 4773 | 75000 | 0 | 0.000 | 78.1 | 16.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 97 | 138 | 252 | 72.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
