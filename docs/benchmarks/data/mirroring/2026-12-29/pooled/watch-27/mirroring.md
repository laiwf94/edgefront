| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 228 | 2067 | 5386 | 75000 | 0 | 0.000 | 91.6 | 17.4 |
| 2 | no mirror | 120 | 185 | 526 | 5933 | 75000 | 0 | 0.000 | 90.9 | 16.8 |
| 3 | no mirror | 122 | 177 | 344 | 1803 | 75000 | 0 | 0.000 | 92.3 | 17.2 |
| 4 | no mirror | 124 | 199 | 583 | 2009 | 75000 | 0 | 0.000 | 94.4 | 17.5 |
| 5 | no mirror | 117 | 167 | 376 | 2359 | 75000 | 0 | 0.000 | 87.7 | 17.1 |
| 6 | no mirror | 120 | 179 | 1185 | 4156 | 75000 | 0 | 0.000 | 89.1 | 16.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 182 | 554 | 91.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
