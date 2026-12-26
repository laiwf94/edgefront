| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 107 | 163 | 354 | 2700 | 75000 | 0 | 0.000 | 75.9 | 17.2 |
| 2 | no mirror | 99 | 142 | 257 | 1732 | 75000 | 0 | 0.000 | 69.7 | 17.1 |
| 3 | no mirror | 105 | 237 | 774 | 4161 | 75000 | 0 | 0.000 | 76.7 | 17.2 |
| 4 | no mirror | 110 | 238 | 1437 | 5057 | 75000 | 0 | 0.000 | 79.3 | 17.4 |
| 5 | no mirror | 109 | 176 | 334 | 4173 | 75000 | 0 | 0.000 | 75.2 | 16.9 |
| 6 | no mirror | 108 | 157 | 312 | 657 | 75000 | 0 | 0.000 | 75.2 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 107 | 169 | 344 | 75.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
