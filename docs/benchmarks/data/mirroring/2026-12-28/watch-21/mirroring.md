| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 103 | 166 | 1061 | 3853 | 75000 | 0 | 0.000 | 76.4 | 17.1 |
| 2 | no mirror | 102 | 163 | 514 | 2908 | 75000 | 0 | 0.000 | 75.7 | 17.5 |
| 3 | no mirror | 105 | 167 | 342 | 2771 | 75000 | 0 | 0.000 | 79.3 | 17.5 |
| 4 | no mirror | 105 | 177 | 373 | 5063 | 75000 | 0 | 0.000 | 79.6 | 17.1 |
| 5 | no mirror | 105 | 190 | 390 | 3305 | 75000 | 0 | 0.000 | 81.1 | 17.2 |
| 6 | no mirror | 100 | 137 | 241 | 4190 | 75000 | 0 | 0.000 | 74.8 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 104 | 166 | 382 | 77.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
