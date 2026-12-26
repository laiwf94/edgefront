| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 111 | 175 | 1811 | 4144 | 75000 | 0 | 0.000 | 76.7 | 17.4 |
| 2 | no mirror | 107 | 175 | 496 | 2123 | 75000 | 0 | 0.000 | 76.9 | 16.9 |
| 3 | no mirror | 105 | 162 | 332 | 1806 | 75000 | 0 | 0.000 | 72.8 | 17.2 |
| 4 | no mirror | 98 | 181 | 370 | 2261 | 75000 | 0 | 0.000 | 69.6 | 16.7 |
| 5 | no mirror | 107 | 158 | 325 | 1603 | 75000 | 0 | 0.000 | 76.3 | 17.1 |
| 6 | no mirror | 100 | 142 | 251 | 1864 | 75000 | 0 | 0.000 | 72.1 | 16.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 106 | 168 | 351 | 74.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
