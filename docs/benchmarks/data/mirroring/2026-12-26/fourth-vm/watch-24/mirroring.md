| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 200 | 452 | 1713 | 75000 | 0 | 0.000 | 82.3 | 16.8 |
| 2 | no mirror | 108 | 171 | 463 | 3475 | 75000 | 0 | 0.000 | 73.7 | 17.2 |
| 3 | no mirror | 106 | 166 | 3590 | 15627 | 75000 | 0 | 0.000 | 76.0 | 16.9 |
| 4 | no mirror | 114 | 185 | 509 | 2548 | 75000 | 0 | 0.000 | 77.7 | 16.9 |
| 5 | no mirror | 110 | 167 | 286 | 839 | 75000 | 0 | 0.000 | 78.8 | 16.6 |
| 6 | no mirror | 114 | 193 | 401 | 3872 | 75000 | 0 | 0.000 | 75.5 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 112 | 178 | 458 | 76.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
