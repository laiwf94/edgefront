| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 118 | 399 | 3211 | 5456 | 75000 | 0 | 0.000 | 90.8 | 16.7 |
| 2 | no mirror | 118 | 205 | 883 | 3221 | 75000 | 0 | 0.000 | 92.1 | 17.2 |
| 3 | no mirror | 124 | 1477 | 8970 | 18785 | 75000 | 0 | 0.000 | 97.1 | 17.6 |
| 4 | no mirror | 119 | 176 | 309 | 997 | 75000 | 0 | 0.000 | 91.9 | 17.1 |
| 5 | no mirror | 120 | 192 | 791 | 3353 | 75000 | 0 | 0.000 | 92.8 | 17.6 |
| 6 | no mirror | 126 | 255 | 4837 | 13915 | 75000 | 0 | 0.000 | 98.3 | 18.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 230 | 2047 | 92.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
