| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 175 | 266 | 3518 | 7554 | 75000 | 0 | 0.000 | 129.9 | 17.3 |
| 2 | no mirror | 172 | 249 | 426 | 2301 | 75000 | 0 | 0.000 | 130.4 | 17.0 |
| 3 | no mirror | 172 | 257 | 1892 | 5665 | 75000 | 0 | 0.000 | 130.4 | 17.2 |
| 4 | no mirror | 170 | 247 | 471 | 4291 | 75000 | 0 | 0.000 | 127.7 | 16.3 |
| 5 | no mirror | 177 | 317 | 1711 | 4563 | 75000 | 0 | 0.000 | 133.1 | 17.1 |
| 6 | no mirror | 181 | 303 | 1878 | 4406 | 75000 | 0 | 0.000 | 135.3 | 16.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 174 | 261 | 1795 | 130.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
