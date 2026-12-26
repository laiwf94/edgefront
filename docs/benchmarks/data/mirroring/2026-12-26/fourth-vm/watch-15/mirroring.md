| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 96 | 132 | 412 | 5531 | 75000 | 0 | 0.000 | 66.7 | 17.2 |
| 2 | no mirror | 99 | 146 | 237 | 1006 | 75000 | 0 | 0.000 | 69.3 | 17.0 |
| 3 | no mirror | 98 | 138 | 225 | 1544 | 75000 | 0 | 0.000 | 69.3 | 17.0 |
| 4 | no mirror | 100 | 170 | 371 | 3176 | 75000 | 0 | 0.000 | 72.1 | 16.7 |
| 5 | no mirror | 105 | 154 | 370 | 2271 | 75000 | 0 | 0.000 | 71.5 | 16.7 |
| 6 | no mirror | 108 | 182 | 422 | 3812 | 75000 | 0 | 0.000 | 78.9 | 16.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 99 | 150 | 370 | 70.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
