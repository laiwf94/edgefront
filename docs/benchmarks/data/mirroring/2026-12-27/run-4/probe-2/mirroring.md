| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 125 | 181 | 330 | 3813 | 75000 | 0 | 0.000 | 89.9 | 17.1 |
| 2 | no mirror | 129 | 190 | 349 | 1940 | 75000 | 0 | 0.000 | 92.8 | 17.1 |
| 3 | no mirror | 120 | 180 | 373 | 4209 | 75000 | 0 | 0.000 | 87.5 | 17.2 |
| 4 | no mirror | 123 | 179 | 524 | 5791 | 75000 | 0 | 0.000 | 90.4 | 17.8 |
| 5 | no mirror | 117 | 168 | 252 | 2378 | 75000 | 0 | 0.000 | 85.3 | 17.1 |
| 6 | no mirror | 112 | 173 | 339 | 1443 | 75000 | 0 | 0.000 | 81.5 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 180 | 344 | 88.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
