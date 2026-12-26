| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 129 | 194 | 492 | 2840 | 75000 | 0 | 0.000 | 98.3 | 15.9 |
| 2 | no mirror | 128 | 205 | 1132 | 4064 | 75000 | 0 | 0.000 | 98.8 | 15.2 |
| 3 | no mirror | 132 | 605 | 4141 | 10320 | 75000 | 0 | 0.000 | 104.0 | 15.9 |
| 4 | no mirror | 122 | 178 | 1388 | 4148 | 75000 | 0 | 0.000 | 93.3 | 15.9 |
| 5 | no mirror | 127 | 217 | 588 | 4909 | 75000 | 0 | 0.000 | 97.3 | 15.8 |
| 6 | no mirror | 134 | 249 | 1061 | 4934 | 75000 | 0 | 0.000 | 102.0 | 16.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 129 | 211 | 1096 | 98.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
