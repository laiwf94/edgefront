| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 114 | 175 | 300 | 2046 | 75000 | 0 | 0.000 | 81.1 | 16.7 |
| 2 | no mirror | 123 | 183 | 254 | 2191 | 75000 | 0 | 0.000 | 92.4 | 16.6 |
| 3 | no mirror | 123 | 185 | 315 | 4082 | 75000 | 0 | 0.000 | 91.7 | 17.8 |
| 4 | no mirror | 108 | 167 | 497 | 4154 | 75000 | 0 | 0.000 | 79.5 | 17.6 |
| 5 | no mirror | 113 | 168 | 291 | 1562 | 75000 | 0 | 0.000 | 83.7 | 17.7 |
| 6 | no mirror | 106 | 160 | 228 | 1629 | 75000 | 0 | 0.000 | 79.1 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 114 | 172 | 295 | 82.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
