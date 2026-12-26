| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 101 | 163 | 328 | 1909 | 75000 | 0 | 0.000 | 69.2 | 17.3 |
| 2 | no mirror | 103 | 153 | 307 | 1653 | 75000 | 0 | 0.000 | 71.9 | 17.2 |
| 3 | no mirror | 104 | 147 | 379 | 4452 | 75000 | 0 | 0.000 | 71.9 | 17.1 |
| 4 | no mirror | 111 | 166 | 280 | 952 | 75000 | 0 | 0.000 | 76.1 | 16.9 |
| 5 | no mirror | 114 | 176 | 613 | 3740 | 75000 | 0 | 0.000 | 82.0 | 17.2 |
| 6 | no mirror | 105 | 142 | 543 | 6182 | 75000 | 0 | 0.000 | 73.9 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 105 | 158 | 354 | 72.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
