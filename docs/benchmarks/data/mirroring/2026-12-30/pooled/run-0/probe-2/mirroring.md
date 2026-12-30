| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 177 | 295 | 847 | 6030 | 75000 | 0 | 0.000 | 130.8 | 17.4 |
| 2 | no mirror | 175 | 271 | 786 | 3036 | 75000 | 0 | 0.000 | 130.5 | 17.4 |
| 3 | no mirror | 174 | 290 | 724 | 3982 | 75000 | 0 | 0.000 | 131.2 | 17.3 |
| 4 | no mirror | 175 | 291 | 1341 | 5349 | 75000 | 0 | 0.000 | 131.5 | 17.3 |
| 5 | no mirror | 172 | 285 | 1525 | 5269 | 75000 | 0 | 0.000 | 128.9 | 16.6 |
| 6 | no mirror | 160 | 232 | 568 | 4231 | 75000 | 0 | 0.000 | 118.7 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 174 | 287 | 817 | 130.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
