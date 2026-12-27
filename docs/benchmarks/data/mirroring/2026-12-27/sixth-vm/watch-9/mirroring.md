| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 84 | 112 | 188 | 3759 | 75000 | 0 | 0.000 | 63.9 | 16.6 |
| 2 | no mirror | 93 | 121 | 163 | 3659 | 75000 | 0 | 0.000 | 69.9 | 17.4 |
| 3 | no mirror | 91 | 123 | 184 | 1436 | 75000 | 0 | 0.000 | 68.5 | 17.8 |
| 4 | no mirror | 92 | 124 | 212 | 1680 | 75000 | 0 | 0.000 | 68.7 | 17.5 |
| 5 | no mirror | 87 | 123 | 185 | 562 | 75000 | 0 | 0.000 | 65.9 | 17.4 |
| 6 | no mirror | 86 | 121 | 232 | 2059 | 75000 | 0 | 0.000 | 65.5 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 89 | 122 | 187 | 67.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
