| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 84 | 140 | 237 | 989 | 75000 | 0 | 0.000 | 62.9 | 17.4 |
| 2 | no mirror | 88 | 123 | 274 | 2179 | 75000 | 0 | 0.000 | 67.5 | 17.4 |
| 3 | no mirror | 87 | 120 | 703 | 3846 | 75000 | 0 | 0.000 | 66.4 | 17.0 |
| 4 | no mirror | 84 | 116 | 197 | 727 | 75000 | 0 | 0.000 | 63.2 | 17.2 |
| 5 | no mirror | 84 | 118 | 173 | 2277 | 75000 | 0 | 0.000 | 63.3 | 16.9 |
| 6 | no mirror | 80 | 107 | 158 | 2092 | 75000 | 0 | 0.000 | 60.4 | 17.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 84 | 119 | 217 | 63.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
