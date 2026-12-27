| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 117 | 170 | 295 | 1989 | 75000 | 0 | 0.000 | 85.7 | 17.4 |
| 2 | no mirror | 115 | 167 | 280 | 2939 | 75000 | 0 | 0.000 | 86.1 | 17.3 |
| 3 | no mirror | 116 | 168 | 256 | 830 | 75000 | 0 | 0.000 | 86.0 | 16.9 |
| 4 | no mirror | 115 | 164 | 262 | 1532 | 75000 | 0 | 0.000 | 82.7 | 17.7 |
| 5 | no mirror | 117 | 166 | 275 | 3705 | 75000 | 0 | 0.000 | 86.9 | 17.2 |
| 6 | no mirror | 110 | 148 | 243 | 851 | 75000 | 0 | 0.000 | 79.2 | 17.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 166 | 268 | 85.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
