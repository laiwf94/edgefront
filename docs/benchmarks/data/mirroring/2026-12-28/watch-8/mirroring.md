| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 108 | 156 | 335 | 2986 | 75000 | 0 | 0.000 | 83.7 | 16.7 |
| 2 | no mirror | 107 | 160 | 377 | 3472 | 75000 | 0 | 0.000 | 80.3 | 17.3 |
| 3 | no mirror | 110 | 166 | 453 | 2091 | 75000 | 0 | 0.000 | 84.0 | 16.8 |
| 4 | no mirror | 108 | 195 | 431 | 3222 | 75000 | 0 | 0.000 | 83.3 | 17.0 |
| 5 | no mirror | 112 | 205 | 11379 | 24291 | 75000 | 0 | 0.000 | 85.3 | 17.6 |
| 6 | no mirror | 110 | 171 | 2955 | 6010 | 75000 | 0 | 0.000 | 83.7 | 18.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 109 | 168 | 442 | 83.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
