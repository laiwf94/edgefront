| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 105 | 624 | 14221 | 27009 | 75000 | 0 | 0.000 | 79.9 | 17.4 |
| 2 | no mirror | 104 | 143 | 244 | 1337 | 75000 | 0 | 0.000 | 78.7 | 17.2 |
| 3 | no mirror | 105 | 140 | 195 | 661 | 75000 | 0 | 0.000 | 78.0 | 17.1 |
| 4 | no mirror | 105 | 142 | 235 | 1370 | 75000 | 0 | 0.000 | 78.5 | 17.2 |
| 5 | no mirror | 107 | 159 | 333 | 3477 | 75000 | 0 | 0.000 | 78.7 | 17.3 |
| 6 | no mirror | 103 | 145 | 285 | 943 | 75000 | 0 | 0.000 | 78.3 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 105 | 144 | 264 | 78.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
