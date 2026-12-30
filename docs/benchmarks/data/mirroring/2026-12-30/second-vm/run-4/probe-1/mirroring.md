| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 125 | 189 | 427 | 1384 | 75000 | 0 | 0.000 | 96.7 | 17.2 |
| 2 | no mirror | 123 | 187 | 537 | 2229 | 75000 | 0 | 0.000 | 91.9 | 17.1 |
| 3 | no mirror | 123 | 186 | 620 | 3156 | 75000 | 0 | 0.000 | 95.2 | 17.1 |
| 4 | no mirror | 118 | 177 | 518 | 4060 | 75000 | 0 | 0.000 | 90.5 | 17.2 |
| 5 | no mirror | 122 | 185 | 496 | 1505 | 75000 | 0 | 0.000 | 91.6 | 17.0 |
| 6 | no mirror | 123 | 205 | 1511 | 9085 | 75000 | 0 | 0.000 | 94.5 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 186 | 527 | 93.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
