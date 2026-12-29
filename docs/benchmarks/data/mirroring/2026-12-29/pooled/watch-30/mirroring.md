| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 182 | 431 | 2261 | 75000 | 0 | 0.000 | 89.3 | 17.5 |
| 2 | no mirror | 122 | 193 | 372 | 1630 | 75000 | 0 | 0.000 | 93.9 | 17.1 |
| 3 | no mirror | 119 | 184 | 544 | 2776 | 75000 | 0 | 0.000 | 88.5 | 16.9 |
| 4 | no mirror | 119 | 176 | 379 | 1789 | 75000 | 0 | 0.000 | 90.3 | 17.6 |
| 5 | no mirror | 118 | 181 | 636 | 4073 | 75000 | 0 | 0.000 | 89.5 | 17.3 |
| 6 | no mirror | 119 | 178 | 673 | 4314 | 75000 | 0 | 0.000 | 89.9 | 16.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 119 | 181 | 488 | 89.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
