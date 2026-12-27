| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 178 | 246 | 1762 | 75000 | 0 | 0.000 | 87.2 | 17.3 |
| 2 | no mirror | 115 | 157 | 192 | 2298 | 75000 | 0 | 0.000 | 83.2 | 17.3 |
| 3 | no mirror | 118 | 169 | 258 | 1108 | 75000 | 0 | 0.000 | 85.1 | 17.1 |
| 4 | no mirror | 126 | 192 | 2057 | 4381 | 75000 | 0 | 0.000 | 88.1 | 17.8 |
| 5 | no mirror | 129 | 181 | 207 | 2403 | 75000 | 0 | 0.000 | 96.0 | 16.6 |
| 6 | no mirror | 122 | 172 | 234 | 863 | 75000 | 0 | 0.000 | 89.6 | 16.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 122 | 175 | 240 | 87.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
