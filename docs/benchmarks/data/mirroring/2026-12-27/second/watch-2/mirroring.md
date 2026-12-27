| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 118 | 176 | 305 | 3053 | 75000 | 0 | 0.000 | 85.9 | 17.3 |
| 2 | no mirror | 130 | 198 | 277 | 1248 | 75000 | 0 | 0.000 | 93.6 | 16.4 |
| 3 | no mirror | 127 | 199 | 317 | 1659 | 75000 | 0 | 0.000 | 90.5 | 16.6 |
| 4 | no mirror | 119 | 171 | 245 | 2617 | 75000 | 0 | 0.000 | 87.6 | 16.8 |
| 5 | no mirror | 111 | 146 | 248 | 2818 | 75000 | 0 | 0.000 | 78.5 | 17.9 |
| 6 | no mirror | 125 | 200 | 323 | 4059 | 75000 | 0 | 0.000 | 85.9 | 17.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 122 | 187 | 291 | 86.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
