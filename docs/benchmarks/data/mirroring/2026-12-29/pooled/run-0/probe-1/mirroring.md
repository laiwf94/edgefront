| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 211 | 722 | 4162 | 75000 | 0 | 0.000 | 94.3 | 17.4 |
| 2 | no mirror | 120 | 220 | 2220 | 5496 | 75000 | 0 | 0.000 | 90.7 | 17.3 |
| 3 | no mirror | 116 | 197 | 540 | 3553 | 75000 | 0 | 0.000 | 88.3 | 17.6 |
| 4 | no mirror | 119 | 173 | 386 | 1409 | 75000 | 0 | 0.000 | 91.7 | 17.2 |
| 5 | no mirror | 117 | 175 | 493 | 6154 | 75000 | 0 | 0.000 | 89.7 | 17.2 |
| 6 | no mirror | 119 | 187 | 601 | 4151 | 75000 | 0 | 0.000 | 91.9 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 119 | 192 | 570 | 91.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
