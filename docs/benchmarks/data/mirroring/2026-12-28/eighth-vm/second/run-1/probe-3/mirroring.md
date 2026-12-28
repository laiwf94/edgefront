| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 106 | 173 | 798 | 3329 | 75000 | 0 | 0.000 | 81.9 | 17.3 |
| 2 | no mirror | 108 | 192 | 1454 | 3426 | 75000 | 0 | 0.000 | 82.8 | 17.5 |
| 3 | no mirror | 102 | 172 | 632 | 4062 | 75000 | 0 | 0.000 | 76.7 | 17.5 |
| 4 | no mirror | 100 | 183 | 659 | 2972 | 75000 | 0 | 0.000 | 76.3 | 17.6 |
| 5 | no mirror | 104 | 171 | 710 | 5013 | 75000 | 0 | 0.000 | 79.2 | 17.4 |
| 6 | no mirror | 99 | 160 | 725 | 4379 | 75000 | 0 | 0.000 | 76.7 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 103 | 172 | 718 | 77.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
