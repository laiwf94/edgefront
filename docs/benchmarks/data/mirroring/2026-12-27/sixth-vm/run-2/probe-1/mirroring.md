| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 83 | 116 | 175 | 1198 | 75000 | 0 | 0.000 | 61.9 | 17.2 |
| 2 | no mirror | 79 | 110 | 187 | 1276 | 75000 | 0 | 0.000 | 60.0 | 17.6 |
| 3 | no mirror | 79 | 106 | 150 | 1313 | 75000 | 0 | 0.000 | 59.9 | 17.5 |
| 4 | no mirror | 79 | 105 | 131 | 677 | 75000 | 0 | 0.000 | 59.5 | 17.8 |
| 5 | no mirror | 79 | 106 | 141 | 2026 | 75000 | 0 | 0.000 | 59.7 | 17.4 |
| 6 | no mirror | 80 | 113 | 205 | 1900 | 75000 | 0 | 0.000 | 60.9 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 79 | 108 | 162 | 59.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
