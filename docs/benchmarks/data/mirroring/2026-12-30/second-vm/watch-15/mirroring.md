| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 131 | 258 | 1183 | 2908 | 75000 | 0 | 0.000 | 96.8 | 17.2 |
| 2 | no mirror | 124 | 217 | 574 | 2139 | 75000 | 0 | 0.000 | 92.7 | 17.3 |
| 3 | no mirror | 118 | 189 | 681 | 4269 | 75000 | 0 | 0.000 | 88.9 | 17.1 |
| 4 | no mirror | 127 | 221 | 565 | 1872 | 75000 | 0 | 0.000 | 98.3 | 17.3 |
| 5 | no mirror | 120 | 211 | 570 | 2133 | 75000 | 0 | 0.000 | 91.5 | 16.2 |
| 6 | no mirror | 114 | 170 | 417 | 1562 | 75000 | 0 | 0.000 | 85.2 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 122 | 214 | 572 | 92.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
