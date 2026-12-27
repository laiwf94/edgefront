| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 131 | 218 | 317 | 2036 | 75000 | 0 | 0.000 | 98.9 | 17.5 |
| 2 | no mirror | 130 | 195 | 307 | 1757 | 75000 | 0 | 0.000 | 102.9 | 17.5 |
| 3 | no mirror | 132 | 226 | 1816 | 4286 | 75000 | 0 | 0.000 | 92.9 | 17.4 |
| 4 | no mirror | 133 | 211 | 360 | 4325 | 75000 | 0 | 0.000 | 95.3 | 17.4 |
| 5 | no mirror | 134 | 188 | 266 | 1511 | 75000 | 0 | 0.000 | 98.1 | 17.5 |
| 6 | no mirror | 137 | 224 | 536 | 4229 | 75000 | 0 | 0.000 | 101.7 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 133 | 214 | 339 | 98.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
