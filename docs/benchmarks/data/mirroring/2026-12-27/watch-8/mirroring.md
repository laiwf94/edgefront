| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 113 | 169 | 333 | 3271 | 75000 | 0 | 0.000 | 82.1 | 17.6 |
| 2 | no mirror | 118 | 174 | 271 | 994 | 75000 | 0 | 0.000 | 82.0 | 17.2 |
| 3 | no mirror | 126 | 183 | 301 | 1715 | 75000 | 0 | 0.000 | 93.1 | 17.6 |
| 4 | no mirror | 130 | 191 | 296 | 3708 | 75000 | 0 | 0.000 | 92.0 | 17.4 |
| 5 | no mirror | 129 | 197 | 316 | 1570 | 75000 | 0 | 0.000 | 89.1 | 17.4 |
| 6 | no mirror | 132 | 192 | 325 | 1477 | 75000 | 0 | 0.000 | 98.7 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 128 | 187 | 308 | 90.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
