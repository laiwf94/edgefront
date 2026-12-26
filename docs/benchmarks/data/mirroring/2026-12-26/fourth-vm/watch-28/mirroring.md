| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 104 | 159 | 231 | 863 | 75000 | 0 | 0.000 | 74.3 | 17.1 |
| 2 | no mirror | 112 | 220 | 655 | 4126 | 75000 | 0 | 0.000 | 73.1 | 17.3 |
| 3 | no mirror | 108 | 175 | 562 | 2961 | 75000 | 0 | 0.000 | 78.0 | 16.9 |
| 4 | no mirror | 100 | 142 | 2472 | 8442 | 75000 | 0 | 0.000 | 70.3 | 17.5 |
| 5 | no mirror | 103 | 147 | 277 | 1326 | 75000 | 0 | 0.000 | 71.7 | 17.2 |
| 6 | no mirror | 115 | 168 | 268 | 3357 | 75000 | 0 | 0.000 | 82.0 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 106 | 163 | 419 | 73.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
