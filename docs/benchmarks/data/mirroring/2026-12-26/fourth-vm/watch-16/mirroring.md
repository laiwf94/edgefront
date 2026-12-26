| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 110 | 185 | 334 | 3515 | 75000 | 0 | 0.000 | 78.4 | 17.1 |
| 2 | no mirror | 103 | 163 | 460 | 2565 | 75000 | 0 | 0.000 | 72.9 | 17.2 |
| 3 | no mirror | 99 | 144 | 317 | 2761 | 75000 | 0 | 0.000 | 70.3 | 17.2 |
| 4 | no mirror | 102 | 160 | 319 | 798 | 75000 | 0 | 0.000 | 75.3 | 17.0 |
| 5 | no mirror | 102 | 159 | 396 | 1032 | 75000 | 0 | 0.000 | 75.7 | 16.7 |
| 6 | no mirror | 100 | 149 | 252 | 1387 | 75000 | 0 | 0.000 | 71.3 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 102 | 160 | 327 | 74.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
