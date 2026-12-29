| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 123 | 213 | 1916 | 6965 | 75000 | 0 | 0.000 | 96.1 | 17.2 |
| 2 | no mirror | 120 | 189 | 1129 | 8653 | 75000 | 0 | 0.000 | 91.5 | 17.5 |
| 3 | no mirror | 125 | 226 | 4172 | 6969 | 75000 | 0 | 0.000 | 97.5 | 17.3 |
| 4 | no mirror | 121 | 182 | 499 | 2410 | 75000 | 0 | 0.000 | 94.1 | 17.5 |
| 5 | no mirror | 119 | 180 | 499 | 4249 | 75000 | 0 | 0.000 | 91.3 | 17.3 |
| 6 | no mirror | 122 | 192 | 505 | 4292 | 75000 | 0 | 0.000 | 94.5 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 191 | 817 | 94.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
