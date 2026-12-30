| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 148 | 222 | 313 | 2066 | 75000 | 0 | 0.000 | 113.9 | 17.0 |
| 2 | no mirror | 146 | 226 | 615 | 4943 | 75000 | 0 | 0.000 | 111.3 | 16.8 |
| 3 | no mirror | 145 | 213 | 563 | 3974 | 75000 | 0 | 0.000 | 112.4 | 16.0 |
| 4 | no mirror | 147 | 219 | 419 | 4519 | 75000 | 0 | 0.000 | 109.6 | 16.8 |
| 5 | no mirror | 152 | 227 | 369 | 2459 | 75000 | 0 | 0.000 | 116.9 | 17.0 |
| 6 | no mirror | 151 | 231 | 345 | 1602 | 75000 | 0 | 0.000 | 117.2 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 148 | 224 | 394 | 113.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
