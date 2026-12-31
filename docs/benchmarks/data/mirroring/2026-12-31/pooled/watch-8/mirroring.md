| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 237 | 2531 | 5754 | 75000 | 0 | 0.000 | 83.6 | 17.3 |
| 2 | no mirror | 117 | 236 | 600 | 3073 | 75000 | 0 | 0.000 | 84.1 | 16.8 |
| 3 | no mirror | 116 | 240 | 548 | 1178 | 75000 | 0 | 0.000 | 81.5 | 17.1 |
| 4 | no mirror | 115 | 243 | 2687 | 8375 | 75000 | 0 | 0.000 | 82.3 | 17.2 |
| 5 | no mirror | 113 | 209 | 561 | 2896 | 75000 | 0 | 0.000 | 81.6 | 16.6 |
| 6 | no mirror | 111 | 189 | 408 | 1654 | 75000 | 0 | 0.000 | 80.0 | 16.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 115 | 236 | 580 | 81.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
