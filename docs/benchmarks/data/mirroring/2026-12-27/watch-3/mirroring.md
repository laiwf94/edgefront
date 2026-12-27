| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 130 | 183 | 258 | 988 | 75000 | 0 | 0.000 | 95.1 | 16.9 |
| 2 | no mirror | 131 | 178 | 254 | 1907 | 75000 | 0 | 0.000 | 94.7 | 17.5 |
| 3 | no mirror | 123 | 176 | 381 | 4189 | 75000 | 0 | 0.000 | 86.8 | 17.6 |
| 4 | no mirror | 118 | 190 | 377 | 4396 | 75000 | 0 | 0.000 | 90.9 | 17.5 |
| 5 | no mirror | 134 | 201 | 296 | 1020 | 75000 | 0 | 0.000 | 97.9 | 16.7 |
| 6 | no mirror | 131 | 193 | 821 | 4085 | 75000 | 0 | 0.000 | 94.1 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 130 | 187 | 337 | 94.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
