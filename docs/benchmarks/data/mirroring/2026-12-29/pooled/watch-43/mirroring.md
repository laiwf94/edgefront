| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 115 | 175 | 556 | 2533 | 75000 | 0 | 0.000 | 86.8 | 17.1 |
| 2 | no mirror | 114 | 161 | 403 | 4368 | 75000 | 0 | 0.000 | 86.3 | 17.6 |
| 3 | no mirror | 115 | 188 | 396 | 1316 | 75000 | 0 | 0.000 | 90.4 | 16.9 |
| 4 | no mirror | 119 | 193 | 697 | 4044 | 75000 | 0 | 0.000 | 92.8 | 18.1 |
| 5 | no mirror | 109 | 152 | 231 | 1064 | 75000 | 0 | 0.000 | 81.3 | 17.3 |
| 6 | no mirror | 113 | 165 | 587 | 1153 | 75000 | 0 | 0.000 | 84.0 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 114 | 170 | 479 | 86.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
