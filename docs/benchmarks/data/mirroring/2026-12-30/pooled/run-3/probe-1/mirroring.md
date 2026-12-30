| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 146 | 217 | 346 | 3164 | 75000 | 0 | 0.000 | 112.4 | 17.2 |
| 2 | no mirror | 146 | 213 | 407 | 2456 | 75000 | 0 | 0.000 | 108.8 | 16.9 |
| 3 | no mirror | 145 | 212 | 322 | 1574 | 75000 | 0 | 0.000 | 112.8 | 17.3 |
| 4 | no mirror | 152 | 234 | 1452 | 6976 | 75000 | 0 | 0.000 | 115.9 | 17.2 |
| 5 | no mirror | 147 | 224 | 321 | 1269 | 75000 | 0 | 0.000 | 111.6 | 16.6 |
| 6 | no mirror | 154 | 270 | 1219 | 3462 | 75000 | 0 | 0.000 | 116.7 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 146 | 221 | 377 | 112.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
