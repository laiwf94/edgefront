| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 125 | 231 | 2449 | 5997 | 75000 | 0 | 0.000 | 90.7 | 16.9 |
| 2 | no mirror | 111 | 189 | 526 | 5988 | 75000 | 0 | 0.000 | 81.1 | 17.5 |
| 3 | no mirror | 117 | 185 | 413 | 2035 | 75000 | 0 | 0.000 | 82.1 | 17.2 |
| 4 | no mirror | 120 | 206 | 422 | 1059 | 75000 | 0 | 0.000 | 87.9 | 17.3 |
| 5 | no mirror | 123 | 222 | 1321 | 4109 | 75000 | 0 | 0.000 | 89.2 | 17.1 |
| 6 | no mirror | 118 | 194 | 565 | 2086 | 75000 | 0 | 0.000 | 82.9 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 119 | 200 | 545 | 85.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
