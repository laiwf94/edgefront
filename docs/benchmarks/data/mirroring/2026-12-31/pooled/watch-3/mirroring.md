| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 200 | 1869 | 3998 | 75000 | 0 | 0.000 | 81.5 | 17.4 |
| 2 | no mirror | 123 | 197 | 451 | 5262 | 75000 | 0 | 0.000 | 84.1 | 17.4 |
| 3 | no mirror | 115 | 188 | 369 | 1577 | 75000 | 0 | 0.000 | 82.5 | 17.3 |
| 4 | no mirror | 121 | 201 | 625 | 2931 | 75000 | 0 | 0.000 | 86.7 | 17.1 |
| 5 | no mirror | 113 | 189 | 463 | 2076 | 75000 | 0 | 0.000 | 83.7 | 17.1 |
| 6 | no mirror | 120 | 192 | 506 | 2855 | 75000 | 0 | 0.000 | 81.6 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 118 | 194 | 484 | 83.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
