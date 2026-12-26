| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 108 | 174 | 1236 | 5526 | 75000 | 0 | 0.000 | 76.5 | 17.4 |
| 2 | no mirror | 103 | 154 | 319 | 4019 | 75000 | 0 | 0.000 | 71.1 | 17.2 |
| 3 | no mirror | 102 | 154 | 301 | 1337 | 75000 | 0 | 0.000 | 71.9 | 17.3 |
| 4 | no mirror | 102 | 171 | 310 | 829 | 75000 | 0 | 0.000 | 69.9 | 17.2 |
| 5 | no mirror | 99 | 140 | 291 | 1931 | 75000 | 0 | 0.000 | 70.9 | 16.8 |
| 6 | no mirror | 107 | 151 | 297 | 1008 | 75000 | 0 | 0.000 | 70.5 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 102 | 154 | 305 | 71.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
