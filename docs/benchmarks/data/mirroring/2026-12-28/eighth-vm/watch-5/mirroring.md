| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 95 | 134 | 2834 | 5540 | 75000 | 0 | 0.000 | 68.9 | 17.3 |
| 2 | no mirror | 96 | 134 | 211 | 1616 | 75000 | 0 | 0.000 | 70.4 | 17.4 |
| 3 | no mirror | 97 | 137 | 310 | 3239 | 75000 | 0 | 0.000 | 71.3 | 17.3 |
| 4 | no mirror | 93 | 129 | 211 | 664 | 75000 | 0 | 0.000 | 68.1 | 17.4 |
| 5 | no mirror | 97 | 134 | 242 | 5534 | 75000 | 0 | 0.000 | 71.6 | 17.5 |
| 6 | no mirror | 94 | 132 | 202 | 4012 | 75000 | 0 | 0.000 | 70.0 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 95 | 134 | 227 | 70.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
