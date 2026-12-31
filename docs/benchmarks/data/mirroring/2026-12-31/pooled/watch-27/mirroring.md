| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 225 | 573 | 3053 | 75000 | 0 | 0.000 | 87.2 | 16.7 |
| 2 | no mirror | 124 | 230 | 761 | 3024 | 75000 | 0 | 0.000 | 87.5 | 17.0 |
| 3 | no mirror | 113 | 233 | 538 | 1549 | 75000 | 0 | 0.000 | 81.7 | 17.2 |
| 4 | no mirror | 116 | 193 | 502 | 3459 | 75000 | 0 | 0.000 | 81.1 | 17.4 |
| 5 | no mirror | 115 | 263 | 671 | 1605 | 75000 | 0 | 0.000 | 82.9 | 17.3 |
| 6 | no mirror | 115 | 215 | 500 | 1696 | 75000 | 0 | 0.000 | 79.1 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 227 | 556 | 82.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
