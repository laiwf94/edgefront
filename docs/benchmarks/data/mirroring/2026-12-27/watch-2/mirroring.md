| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 121 | 187 | 1128 | 5426 | 75000 | 0 | 0.000 | 88.8 | 16.7 |
| 2 | no mirror | 135 | 201 | 333 | 2785 | 75000 | 0 | 0.000 | 100.0 | 17.5 |
| 3 | no mirror | 127 | 226 | 468 | 2346 | 75000 | 0 | 0.000 | 92.1 | 17.3 |
| 4 | no mirror | 137 | 219 | 475 | 4279 | 75000 | 0 | 0.000 | 98.3 | 17.0 |
| 5 | no mirror | 134 | 202 | 380 | 1190 | 75000 | 0 | 0.000 | 102.1 | 17.2 |
| 6 | no mirror | 127 | 210 | 839 | 2740 | 75000 | 0 | 0.000 | 96.0 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 130 | 206 | 472 | 97.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
