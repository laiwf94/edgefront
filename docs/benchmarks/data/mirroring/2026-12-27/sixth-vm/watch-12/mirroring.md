| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 95 | 135 | 236 | 839 | 75000 | 0 | 0.000 | 72.4 | 17.3 |
| 2 | no mirror | 90 | 122 | 201 | 1158 | 75000 | 0 | 0.000 | 67.9 | 17.4 |
| 3 | no mirror | 93 | 173 | 397 | 1988 | 75000 | 0 | 0.000 | 70.5 | 17.2 |
| 4 | no mirror | 96 | 133 | 217 | 813 | 75000 | 0 | 0.000 | 73.2 | 16.1 |
| 5 | no mirror | 91 | 157 | 260 | 1750 | 75000 | 0 | 0.000 | 68.8 | 17.4 |
| 6 | no mirror | 90 | 153 | 244 | 2891 | 75000 | 0 | 0.000 | 69.5 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 92 | 144 | 240 | 70.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
