| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 111 | 233 | 1028 | 6322 | 75000 | 0 | 0.000 | 76.9 | 17.0 |
| 2 | no mirror | 109 | 217 | 539 | 1704 | 75000 | 0 | 0.000 | 77.7 | 17.1 |
| 3 | no mirror | 110 | 199 | 701 | 4828 | 75000 | 0 | 0.000 | 78.9 | 17.3 |
| 4 | no mirror | 106 | 196 | 450 | 1592 | 75000 | 0 | 0.000 | 76.3 | 17.0 |
| 5 | no mirror | 105 | 286 | 606 | 1500 | 75000 | 0 | 0.000 | 77.1 | 16.7 |
| 6 | no mirror | 115 | 229 | 653 | 4224 | 75000 | 0 | 0.000 | 82.5 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 110 | 223 | 630 | 77.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
