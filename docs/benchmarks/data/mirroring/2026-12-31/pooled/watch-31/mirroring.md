| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 110 | 198 | 566 | 4083 | 75000 | 0 | 0.000 | 76.7 | 17.0 |
| 2 | no mirror | 109 | 265 | 2458 | 5355 | 75000 | 0 | 0.000 | 76.4 | 16.9 |
| 3 | no mirror | 108 | 223 | 546 | 2992 | 75000 | 0 | 0.000 | 76.9 | 17.3 |
| 4 | no mirror | 110 | 277 | 739 | 1659 | 75000 | 0 | 0.000 | 79.2 | 17.4 |
| 5 | no mirror | 108 | 260 | 638 | 1989 | 75000 | 0 | 0.000 | 78.5 | 17.2 |
| 6 | no mirror | 102 | 257 | 573 | 3818 | 75000 | 0 | 0.000 | 73.2 | 16.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 109 | 258 | 605 | 76.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
