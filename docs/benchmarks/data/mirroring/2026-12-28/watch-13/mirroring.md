| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 104 | 146 | 383 | 2399 | 75000 | 0 | 0.000 | 78.3 | 16.6 |
| 2 | no mirror | 103 | 159 | 393 | 3266 | 75000 | 0 | 0.000 | 77.2 | 17.1 |
| 3 | no mirror | 102 | 141 | 213 | 674 | 75000 | 0 | 0.000 | 74.5 | 17.1 |
| 4 | no mirror | 101 | 158 | 398 | 2390 | 75000 | 0 | 0.000 | 76.1 | 17.2 |
| 5 | no mirror | 103 | 144 | 269 | 4985 | 75000 | 0 | 0.000 | 75.1 | 17.6 |
| 6 | no mirror | 104 | 162 | 287 | 4064 | 75000 | 0 | 0.000 | 75.9 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 103 | 152 | 335 | 76.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
