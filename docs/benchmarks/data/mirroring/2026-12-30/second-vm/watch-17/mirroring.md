| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 186 | 358 | 1528 | 75000 | 0 | 0.000 | 90.5 | 17.5 |
| 2 | no mirror | 123 | 227 | 1549 | 3870 | 75000 | 0 | 0.000 | 93.6 | 17.3 |
| 3 | no mirror | 123 | 214 | 887 | 2815 | 75000 | 0 | 0.000 | 92.4 | 16.1 |
| 4 | no mirror | 127 | 247 | 839 | 2633 | 75000 | 0 | 0.000 | 96.7 | 17.5 |
| 5 | no mirror | 122 | 195 | 419 | 2526 | 75000 | 0 | 0.000 | 89.5 | 17.2 |
| 6 | no mirror | 137 | 328 | 2494 | 8262 | 75000 | 0 | 0.000 | 105.5 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 220 | 863 | 93.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
