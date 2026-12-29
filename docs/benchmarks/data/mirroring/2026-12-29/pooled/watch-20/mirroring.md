| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 124 | 210 | 807 | 7543 | 75000 | 0 | 0.000 | 97.1 | 17.7 |
| 2 | no mirror | 121 | 172 | 365 | 4239 | 75000 | 0 | 0.000 | 93.5 | 17.0 |
| 3 | no mirror | 121 | 237 | 1834 | 3675 | 75000 | 0 | 0.000 | 92.5 | 17.5 |
| 4 | no mirror | 126 | 222 | 936 | 4118 | 75000 | 0 | 0.000 | 97.5 | 17.4 |
| 5 | no mirror | 119 | 178 | 717 | 7061 | 75000 | 0 | 0.000 | 90.8 | 17.1 |
| 6 | no mirror | 120 | 202 | 595 | 4185 | 75000 | 0 | 0.000 | 93.5 | 16.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 206 | 762 | 93.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
