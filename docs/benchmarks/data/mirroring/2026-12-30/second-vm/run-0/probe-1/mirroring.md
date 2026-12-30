| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 177 | 419 | 2212 | 75000 | 0 | 0.000 | 89.7 | 17.0 |
| 2 | no mirror | 117 | 188 | 716 | 4090 | 75000 | 0 | 0.000 | 87.5 | 17.1 |
| 3 | no mirror | 120 | 176 | 475 | 1879 | 75000 | 0 | 0.000 | 91.1 | 16.9 |
| 4 | no mirror | 121 | 304 | 664 | 1638 | 75000 | 0 | 0.000 | 92.1 | 16.6 |
| 5 | no mirror | 120 | 189 | 2030 | 5541 | 75000 | 0 | 0.000 | 89.5 | 17.2 |
| 6 | no mirror | 122 | 261 | 654 | 3273 | 75000 | 0 | 0.000 | 90.1 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 189 | 659 | 89.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
