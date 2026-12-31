| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 256 | 638 | 4161 | 75000 | 0 | 0.000 | 83.5 | 17.1 |
| 2 | no mirror | 116 | 229 | 574 | 4032 | 75000 | 0 | 0.000 | 81.7 | 17.3 |
| 3 | no mirror | 110 | 228 | 683 | 4136 | 75000 | 0 | 0.000 | 78.7 | 17.0 |
| 4 | no mirror | 116 | 221 | 582 | 2011 | 75000 | 0 | 0.000 | 84.1 | 17.5 |
| 5 | no mirror | 115 | 215 | 500 | 2106 | 75000 | 0 | 0.000 | 79.9 | 15.8 |
| 6 | no mirror | 119 | 234 | 648 | 2201 | 75000 | 0 | 0.000 | 84.7 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 229 | 610 | 82.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
