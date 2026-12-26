| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 121 | 176 | 442 | 2121 | 75000 | 0 | 0.000 | 92.0 | 15.4 |
| 2 | no mirror | 122 | 183 | 540 | 3536 | 75000 | 0 | 0.000 | 94.3 | 15.5 |
| 3 | no mirror | 126 | 240 | 665 | 2664 | 75000 | 0 | 0.000 | 94.5 | 15.9 |
| 4 | no mirror | 124 | 181 | 308 | 1874 | 75000 | 0 | 0.000 | 95.1 | 15.9 |
| 5 | no mirror | 125 | 183 | 1796 | 4196 | 75000 | 0 | 0.000 | 96.0 | 16.1 |
| 6 | no mirror | 125 | 189 | 1739 | 4195 | 75000 | 0 | 0.000 | 95.6 | 15.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 124 | 183 | 603 | 94.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
