| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 98 | 140 | 248 | 582 | 75000 | 0 | 0.000 | 68.1 | 17.1 |
| 2 | no mirror | 105 | 157 | 288 | 1598 | 75000 | 0 | 0.000 | 76.8 | 17.0 |
| 3 | no mirror | 111 | 158 | 256 | 2584 | 75000 | 0 | 0.000 | 79.3 | 16.8 |
| 4 | no mirror | 104 | 153 | 395 | 5670 | 75000 | 0 | 0.000 | 75.3 | 17.5 |
| 5 | no mirror | 98 | 135 | 259 | 891 | 75000 | 0 | 0.000 | 69.7 | 16.8 |
| 6 | no mirror | 100 | 154 | 426 | 3000 | 75000 | 0 | 0.000 | 71.1 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 102 | 153 | 274 | 73.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
