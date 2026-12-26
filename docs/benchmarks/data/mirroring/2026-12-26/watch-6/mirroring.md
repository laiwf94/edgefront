| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 184 | 542 | 2525 | 75000 | 0 | 0.000 | 95.1 | 15.7 |
| 2 | no mirror | 118 | 174 | 400 | 2329 | 75000 | 0 | 0.000 | 88.8 | 15.0 |
| 3 | no mirror | 121 | 172 | 417 | 3293 | 75000 | 0 | 0.000 | 92.8 | 15.2 |
| 4 | no mirror | 120 | 175 | 1492 | 7683 | 75000 | 0 | 0.000 | 91.9 | 15.9 |
| 5 | no mirror | 121 | 169 | 377 | 2997 | 75000 | 0 | 0.000 | 91.1 | 15.3 |
| 6 | no mirror | 118 | 164 | 452 | 3489 | 75000 | 0 | 0.000 | 89.9 | 15.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 173 | 434 | 91.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
