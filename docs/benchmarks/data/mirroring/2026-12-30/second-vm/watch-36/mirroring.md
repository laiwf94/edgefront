| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 127 | 286 | 911 | 2393 | 75000 | 0 | 0.000 | 93.7 | 17.0 |
| 2 | no mirror | 128 | 328 | 2230 | 9208 | 75000 | 0 | 0.000 | 100.7 | 16.8 |
| 3 | no mirror | 128 | 301 | 1442 | 3410 | 75000 | 0 | 0.000 | 98.5 | 16.5 |
| 4 | no mirror | 128 | 291 | 1634 | 4312 | 75000 | 0 | 0.000 | 99.6 | 17.1 |
| 5 | no mirror | 126 | 224 | 808 | 3066 | 75000 | 0 | 0.000 | 96.0 | 16.4 |
| 6 | no mirror | 126 | 241 | 1950 | 6427 | 75000 | 0 | 0.000 | 97.1 | 17.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 127 | 288 | 1538 | 97.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
