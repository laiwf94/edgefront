| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 113 | 256 | 2798 | 7169 | 75000 | 0 | 0.000 | 79.5 | 16.8 |
| 2 | no mirror | 115 | 194 | 513 | 3943 | 75000 | 0 | 0.000 | 79.7 | 17.0 |
| 3 | no mirror | 121 | 193 | 383 | 1646 | 75000 | 0 | 0.000 | 83.5 | 16.9 |
| 4 | no mirror | 121 | 195 | 444 | 4029 | 75000 | 0 | 0.000 | 87.5 | 17.1 |
| 5 | no mirror | 118 | 186 | 440 | 2645 | 75000 | 0 | 0.000 | 85.2 | 17.2 |
| 6 | no mirror | 112 | 175 | 380 | 4140 | 75000 | 0 | 0.000 | 80.0 | 16.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 194 | 442 | 81.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
