| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 112 | 198 | 492 | 3964 | 75000 | 0 | 0.000 | 81.1 | 16.7 |
| 2 | no mirror | 116 | 196 | 1748 | 5206 | 75000 | 0 | 0.000 | 84.1 | 17.0 |
| 3 | no mirror | 117 | 193 | 478 | 5302 | 75000 | 0 | 0.000 | 86.0 | 16.7 |
| 4 | no mirror | 117 | 258 | 631 | 2210 | 75000 | 0 | 0.000 | 80.8 | 17.0 |
| 5 | no mirror | 111 | 306 | 3211 | 5705 | 75000 | 0 | 0.000 | 81.1 | 17.3 |
| 6 | no mirror | 119 | 206 | 575 | 2107 | 75000 | 0 | 0.000 | 85.2 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 202 | 603 | 82.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
