| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 80 | 143 | 499 | 2399 | 75000 | 0 | 0.000 | 62.4 | 17.5 |
| 2 | no mirror | 81 | 122 | 677 | 2291 | 75000 | 0 | 0.000 | 61.5 | 17.4 |
| 3 | no mirror | 80 | 110 | 183 | 2091 | 75000 | 0 | 0.000 | 60.5 | 17.4 |
| 4 | no mirror | 81 | 115 | 179 | 444 | 75000 | 0 | 0.000 | 60.9 | 17.5 |
| 5 | no mirror | 79 | 109 | 137 | 2102 | 75000 | 0 | 0.000 | 60.9 | 17.5 |
| 6 | no mirror | 80 | 114 | 196 | 3992 | 75000 | 0 | 0.000 | 61.6 | 16.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 80 | 114 | 190 | 61.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
