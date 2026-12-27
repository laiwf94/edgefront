| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 82 | 113 | 155 | 1998 | 75000 | 0 | 0.000 | 63.2 | 17.7 |
| 2 | no mirror | 79 | 106 | 129 | 503 | 75000 | 0 | 0.000 | 59.5 | 17.4 |
| 3 | no mirror | 81 | 114 | 251 | 1758 | 75000 | 0 | 0.000 | 62.1 | 17.7 |
| 4 | no mirror | 85 | 120 | 172 | 1130 | 75000 | 0 | 0.000 | 65.9 | 17.4 |
| 5 | no mirror | 88 | 119 | 162 | 464 | 75000 | 0 | 0.000 | 64.5 | 17.5 |
| 6 | no mirror | 85 | 113 | 248 | 1766 | 75000 | 0 | 0.000 | 63.3 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 83 | 114 | 167 | 63.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
