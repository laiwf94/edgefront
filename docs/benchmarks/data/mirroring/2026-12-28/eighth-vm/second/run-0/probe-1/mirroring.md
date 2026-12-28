| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 97 | 157 | 281 | 4064 | 75000 | 0 | 0.000 | 74.7 | 17.1 |
| 2 | no mirror | 96 | 131 | 192 | 3834 | 75000 | 0 | 0.000 | 72.8 | 17.9 |
| 3 | no mirror | 98 | 140 | 201 | 3928 | 75000 | 0 | 0.000 | 73.3 | 17.4 |
| 4 | no mirror | 93 | 127 | 199 | 631 | 75000 | 0 | 0.000 | 69.7 | 17.4 |
| 5 | no mirror | 94 | 134 | 744 | 3990 | 75000 | 0 | 0.000 | 72.3 | 17.2 |
| 6 | no mirror | 92 | 126 | 353 | 3950 | 75000 | 0 | 0.000 | 70.5 | 17.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 95 | 132 | 241 | 72.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
