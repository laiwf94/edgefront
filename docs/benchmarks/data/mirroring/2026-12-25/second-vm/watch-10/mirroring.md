| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 107 | 196 | 2304 | 8000 | 75000 | 0 | 0.000 | 80.9 | 15.5 |
| 2 | no mirror | 126 | 230 | 1847 | 6703 | 75000 | 0 | 0.000 | 92.5 | 16.0 |
| 3 | no mirror | 111 | 195 | 1202 | 4221 | 75000 | 0 | 0.000 | 85.2 | 14.9 |
| 4 | no mirror | 108 | 180 | 598 | 3105 | 75000 | 0 | 0.000 | 80.0 | 15.5 |
| 5 | no mirror | 113 | 192 | 894 | 2515 | 75000 | 0 | 0.000 | 83.7 | 15.6 |
| 6 | no mirror | 113 | 286 | 4188 | 10676 | 75000 | 0 | 0.000 | 82.5 | 15.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 112 | 196 | 1525 | 83.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
