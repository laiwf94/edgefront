| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 130 | 241 | 968 | 4416 | 75000 | 0 | 0.000 | 98.8 | 17.5 |
| 2 | no mirror | 127 | 238 | 773 | 4080 | 75000 | 0 | 0.000 | 98.5 | 16.6 |
| 3 | no mirror | 129 | 254 | 1029 | 3192 | 75000 | 0 | 0.000 | 97.1 | 17.3 |
| 4 | no mirror | 124 | 201 | 663 | 4042 | 75000 | 0 | 0.000 | 91.9 | 17.3 |
| 5 | no mirror | 124 | 198 | 492 | 2743 | 75000 | 0 | 0.000 | 92.5 | 17.1 |
| 6 | no mirror | 125 | 185 | 434 | 1711 | 75000 | 0 | 0.000 | 90.7 | 16.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 126 | 219 | 718 | 94.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
