| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 117 | 181 | 276 | 998 | 75000 | 0 | 0.000 | 82.8 | 17.4 |
| 2 | no mirror | 110 | 169 | 230 | 1246 | 75000 | 0 | 0.000 | 80.7 | 17.2 |
| 3 | no mirror | 124 | 184 | 296 | 2175 | 75000 | 0 | 0.000 | 91.3 | 17.4 |
| 4 | no mirror | 113 | 178 | 17580 | 31087 | 75000 | 0 | 0.000 | 83.5 | 17.5 |
| 5 | no mirror | 111 | 171 | 318 | 4201 | 75000 | 0 | 0.000 | 82.3 | 17.8 |
| 6 | no mirror | 105 | 160 | 246 | 890 | 75000 | 0 | 0.000 | 78.4 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 112 | 174 | 286 | 82.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
