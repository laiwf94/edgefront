| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 125 | 185 | 455 | 2768 | 75000 | 0 | 0.000 | 94.9 | 17.1 |
| 2 | no mirror | 119 | 175 | 801 | 3428 | 75000 | 0 | 0.000 | 88.9 | 16.9 |
| 3 | no mirror | 118 | 180 | 444 | 3076 | 75000 | 0 | 0.000 | 89.9 | 16.9 |
| 4 | no mirror | 122 | 178 | 321 | 950 | 75000 | 0 | 0.000 | 88.3 | 16.7 |
| 5 | no mirror | 118 | 179 | 389 | 2476 | 75000 | 0 | 0.000 | 88.8 | 17.0 |
| 6 | no mirror | 123 | 189 | 429 | 2055 | 75000 | 0 | 0.000 | 90.5 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 179 | 437 | 89.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
