| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 100 | 149 | 395 | 2060 | 75000 | 0 | 0.000 | 70.5 | 17.2 |
| 2 | no mirror | 98 | 144 | 296 | 729 | 75000 | 0 | 0.000 | 70.0 | 17.0 |
| 3 | no mirror | 101 | 172 | 341 | 1141 | 75000 | 0 | 0.000 | 71.5 | 16.9 |
| 4 | no mirror | 99 | 143 | 319 | 4437 | 75000 | 0 | 0.000 | 70.9 | 16.5 |
| 5 | no mirror | 99 | 143 | 287 | 4445 | 75000 | 0 | 0.000 | 69.9 | 17.1 |
| 6 | no mirror | 101 | 154 | 365 | 1299 | 75000 | 0 | 0.000 | 72.4 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 99 | 147 | 330 | 70.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
