| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 93 | 124 | 151 | 2636 | 75000 | 0 | 0.000 | 71.9 | 17.2 |
| 2 | no mirror | 95 | 134 | 212 | 1502 | 75000 | 0 | 0.000 | 72.4 | 17.2 |
| 3 | no mirror | 92 | 125 | 205 | 632 | 75000 | 0 | 0.000 | 69.6 | 17.2 |
| 4 | no mirror | 90 | 118 | 194 | 3097 | 75000 | 0 | 0.000 | 67.7 | 17.6 |
| 5 | no mirror | 91 | 119 | 164 | 985 | 75000 | 0 | 0.000 | 68.8 | 17.5 |
| 6 | no mirror | 90 | 117 | 1278 | 3979 | 75000 | 0 | 0.000 | 67.3 | 17.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 91 | 121 | 199 | 69.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
