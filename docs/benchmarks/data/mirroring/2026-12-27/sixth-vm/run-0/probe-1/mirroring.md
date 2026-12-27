| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 90 | 150 | 199 | 2279 | 75000 | 0 | 0.000 | 69.2 | 17.2 |
| 2 | no mirror | 90 | 141 | 230 | 2485 | 75000 | 0 | 0.000 | 68.9 | 17.3 |
| 3 | no mirror | 87 | 120 | 170 | 1009 | 75000 | 0 | 0.000 | 65.9 | 16.9 |
| 4 | no mirror | 88 | 119 | 182 | 1875 | 75000 | 0 | 0.000 | 67.2 | 16.8 |
| 5 | no mirror | 83 | 115 | 159 | 3926 | 75000 | 0 | 0.000 | 63.1 | 17.4 |
| 6 | no mirror | 83 | 129 | 176 | 647 | 75000 | 0 | 0.000 | 63.3 | 17.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 88 | 124 | 179 | 66.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
