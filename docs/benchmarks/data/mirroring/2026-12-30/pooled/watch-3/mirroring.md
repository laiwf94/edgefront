| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 169 | 254 | 1277 | 5421 | 75000 | 0 | 0.000 | 128.7 | 16.8 |
| 2 | no mirror | 166 | 243 | 435 | 5810 | 75000 | 0 | 0.000 | 123.7 | 17.2 |
| 3 | no mirror | 167 | 240 | 399 | 3574 | 75000 | 0 | 0.000 | 125.6 | 17.3 |
| 4 | no mirror | 169 | 252 | 499 | 3620 | 75000 | 0 | 0.000 | 124.7 | 17.5 |
| 5 | no mirror | 168 | 258 | 1017 | 3337 | 75000 | 0 | 0.000 | 124.8 | 16.9 |
| 6 | no mirror | 165 | 250 | 2781 | 5319 | 75000 | 0 | 0.000 | 122.7 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 167 | 251 | 758 | 124.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
