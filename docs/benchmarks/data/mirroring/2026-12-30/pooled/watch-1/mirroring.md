| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 163 | 276 | 2757 | 4875 | 75000 | 0 | 0.000 | 121.1 | 17.2 |
| 2 | no mirror | 168 | 289 | 3426 | 7166 | 75000 | 0 | 0.000 | 123.2 | 17.1 |
| 3 | no mirror | 173 | 306 | 1585 | 4671 | 75000 | 0 | 0.000 | 126.9 | 17.1 |
| 4 | no mirror | 174 | 296 | 3252 | 8524 | 75000 | 0 | 0.000 | 130.7 | 17.2 |
| 5 | no mirror | 170 | 307 | 3400 | 6547 | 75000 | 0 | 0.000 | 122.3 | 17.0 |
| 6 | no mirror | 170 | 252 | 493 | 4160 | 75000 | 0 | 0.000 | 127.5 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 170 | 293 | 3004 | 125.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
