| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 104 | 148 | 356 | 2298 | 75000 | 0 | 0.000 | 72.0 | 17.4 |
| 2 | no mirror | 113 | 173 | 293 | 4040 | 75000 | 0 | 0.000 | 82.1 | 17.3 |
| 3 | no mirror | 115 | 182 | 378 | 1003 | 75000 | 0 | 0.000 | 83.7 | 16.4 |
| 4 | no mirror | 119 | 169 | 300 | 811 | 75000 | 0 | 0.000 | 86.0 | 17.2 |
| 5 | no mirror | 110 | 379 | 1879 | 6288 | 75000 | 0 | 0.000 | 78.0 | 17.1 |
| 6 | no mirror | 107 | 159 | 350 | 1956 | 75000 | 0 | 0.000 | 75.6 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 112 | 171 | 353 | 80.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
