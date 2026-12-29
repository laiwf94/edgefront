| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 118 | 210 | 1738 | 7834 | 75000 | 0 | 0.000 | 87.9 | 17.7 |
| 2 | no mirror | 120 | 450 | 63767 | 77419 | 75000 | 0 | 0.000 | 93.3 | 17.4 |
| 3 | no mirror | 116 | 231 | 1590 | 4036 | 75000 | 0 | 0.000 | 92.3 | 18.1 |
| 4 | no mirror | 114 | 183 | 656 | 3247 | 75000 | 0 | 0.000 | 85.2 | 17.5 |
| 5 | no mirror | 114 | 168 | 399 | 2534 | 75000 | 0 | 0.000 | 85.6 | 16.9 |
| 6 | no mirror | 113 | 186 | 463 | 4204 | 75000 | 0 | 0.000 | 88.9 | 17.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 115 | 198 | 1123 | 88.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
