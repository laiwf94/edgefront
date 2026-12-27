| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 86 | 115 | 239 | 2296 | 75000 | 0 | 0.000 | 64.4 | 17.4 |
| 2 | no mirror | 88 | 306 | 3078 | 15154 | 75000 | 0 | 0.000 | 67.5 | 17.8 |
| 3 | no mirror | 90 | 124 | 196 | 1317 | 75000 | 0 | 0.000 | 66.0 | 17.5 |
| 4 | no mirror | 89 | 132 | 1233 | 5828 | 75000 | 0 | 0.000 | 66.7 | 17.7 |
| 5 | no mirror | 93 | 143 | 238 | 4170 | 75000 | 0 | 0.000 | 71.3 | 17.5 |
| 6 | no mirror | 97 | 158 | 242 | 4117 | 75000 | 0 | 0.000 | 73.9 | 17.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 89 | 138 | 240 | 67.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
