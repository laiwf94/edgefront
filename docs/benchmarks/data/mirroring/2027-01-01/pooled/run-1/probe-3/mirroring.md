| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 106 | 159 | 236 | 1349 | 75000 | 0 | 0.000 | 76.3 | 17.1 |
| 2 | no mirror | 111 | 163 | 360 | 3113 | 75000 | 0 | 0.000 | 78.3 | 16.9 |
| 3 | no mirror | 109 | 159 | 214 | 663 | 75000 | 0 | 0.000 | 80.5 | 17.5 |
| 4 | no mirror | 104 | 159 | 253 | 912 | 75000 | 0 | 0.000 | 73.7 | 17.3 |
| 5 | no mirror | 102 | 148 | 253 | 4873 | 75000 | 0 | 0.000 | 73.3 | 17.1 |
| 6 | no mirror | 102 | 159 | 1831 | 5785 | 75000 | 0 | 0.000 | 72.4 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 105 | 159 | 253 | 75.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
