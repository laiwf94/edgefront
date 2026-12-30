| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 173 | 276 | 623 | 6113 | 75000 | 0 | 0.000 | 126.4 | 17.2 |
| 2 | no mirror | 173 | 271 | 676 | 3229 | 75000 | 0 | 0.000 | 127.6 | 17.1 |
| 3 | no mirror | 175 | 286 | 1175 | 4437 | 75000 | 0 | 0.000 | 128.7 | 17.1 |
| 4 | no mirror | 168 | 262 | 402 | 1571 | 75000 | 0 | 0.000 | 123.7 | 16.8 |
| 5 | no mirror | 169 | 252 | 904 | 4771 | 75000 | 0 | 0.000 | 123.6 | 17.0 |
| 6 | no mirror | 167 | 258 | 1020 | 9341 | 75000 | 0 | 0.000 | 125.7 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 171 | 266 | 790 | 126.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
