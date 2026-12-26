| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 101 | 163 | 325 | 1624 | 75000 | 0 | 0.000 | 70.0 | 17.6 |
| 2 | no mirror | 110 | 177 | 460 | 3256 | 75000 | 0 | 0.000 | 79.1 | 17.0 |
| 3 | no mirror | 104 | 164 | 379 | 1414 | 75000 | 0 | 0.000 | 74.9 | 17.3 |
| 4 | no mirror | 108 | 172 | 348 | 1558 | 75000 | 0 | 0.000 | 73.3 | 17.2 |
| 5 | no mirror | 110 | 165 | 363 | 2655 | 75000 | 0 | 0.000 | 77.1 | 16.9 |
| 6 | no mirror | 111 | 195 | 3889 | 9203 | 75000 | 0 | 0.000 | 78.5 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 109 | 168 | 371 | 76.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
