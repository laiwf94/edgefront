| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 78 | 107 | 164 | 583 | 75000 | 0 | 0.000 | 59.7 | 17.2 |
| 2 | no mirror | 80 | 113 | 168 | 789 | 75000 | 0 | 0.000 | 61.5 | 17.3 |
| 3 | no mirror | 82 | 111 | 144 | 1282 | 75000 | 0 | 0.000 | 62.5 | 16.9 |
| 4 | no mirror | 82 | 118 | 290 | 2701 | 75000 | 0 | 0.000 | 62.0 | 17.3 |
| 5 | no mirror | 80 | 113 | 247 | 4181 | 75000 | 0 | 0.000 | 60.5 | 17.4 |
| 6 | no mirror | 81 | 118 | 218 | 2147 | 75000 | 0 | 0.000 | 62.9 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 81 | 113 | 193 | 61.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
