| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 123 | 239 | 540 | 1544 | 75000 | 0 | 0.000 | 86.1 | 16.8 |
| 2 | no mirror | 122 | 279 | 693 | 2139 | 75000 | 0 | 0.000 | 88.4 | 17.1 |
| 3 | no mirror | 119 | 223 | 817 | 5500 | 75000 | 0 | 0.000 | 84.5 | 17.3 |
| 4 | no mirror | 120 | 221 | 522 | 1848 | 75000 | 0 | 0.000 | 86.1 | 17.3 |
| 5 | no mirror | 112 | 249 | 1174 | 3536 | 75000 | 0 | 0.000 | 79.5 | 17.4 |
| 6 | no mirror | 116 | 285 | 782 | 1610 | 75000 | 0 | 0.000 | 82.7 | 16.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 244 | 738 | 85.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
