| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 101 | 141 | 263 | 2492 | 75000 | 0 | 0.000 | 75.3 | 17.0 |
| 2 | no mirror | 104 | 158 | 247 | 1190 | 75000 | 0 | 0.000 | 78.5 | 17.6 |
| 3 | no mirror | 108 | 166 | 292 | 2191 | 75000 | 0 | 0.000 | 79.5 | 17.3 |
| 4 | no mirror | 102 | 149 | 483 | 1352 | 75000 | 0 | 0.000 | 74.9 | 17.3 |
| 5 | no mirror | 100 | 154 | 234 | 2466 | 75000 | 0 | 0.000 | 75.3 | 17.3 |
| 6 | no mirror | 100 | 150 | 255 | 1941 | 75000 | 0 | 0.000 | 75.6 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 102 | 152 | 259 | 75.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
