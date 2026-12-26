| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 110 | 172 | 315 | 2100 | 75000 | 0 | 0.000 | 78.9 | 17.1 |
| 2 | no mirror | 112 | 284 | 1540 | 5189 | 75000 | 0 | 0.000 | 77.7 | 17.5 |
| 3 | no mirror | 101 | 151 | 270 | 2493 | 75000 | 0 | 0.000 | 73.1 | 16.7 |
| 4 | no mirror | 101 | 166 | 419 | 4727 | 75000 | 0 | 0.000 | 70.3 | 17.3 |
| 5 | no mirror | 109 | 168 | 299 | 1900 | 75000 | 0 | 0.000 | 74.8 | 17.2 |
| 6 | no mirror | 98 | 137 | 192 | 700 | 75000 | 0 | 0.000 | 69.6 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 105 | 167 | 307 | 73.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
