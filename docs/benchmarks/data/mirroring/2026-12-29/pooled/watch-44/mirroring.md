| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 110 | 188 | 455 | 4012 | 75000 | 0 | 0.000 | 85.2 | 16.9 |
| 2 | no mirror | 112 | 158 | 432 | 3916 | 75000 | 0 | 0.000 | 86.5 | 17.3 |
| 3 | no mirror | 118 | 175 | 421 | 1673 | 75000 | 0 | 0.000 | 90.8 | 17.6 |
| 4 | no mirror | 121 | 191 | 539 | 2383 | 75000 | 0 | 0.000 | 91.6 | 16.8 |
| 5 | no mirror | 121 | 233 | 711 | 2146 | 75000 | 0 | 0.000 | 92.0 | 17.2 |
| 6 | no mirror | 113 | 172 | 483 | 3976 | 75000 | 0 | 0.000 | 86.8 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 182 | 469 | 88.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
