| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 126 | 185 | 560 | 4056 | 75000 | 0 | 0.000 | 94.4 | 17.3 |
| 2 | no mirror | 122 | 188 | 716 | 3546 | 75000 | 0 | 0.000 | 90.5 | 16.9 |
| 3 | no mirror | 122 | 190 | 650 | 4114 | 75000 | 0 | 0.000 | 91.5 | 17.4 |
| 4 | no mirror | 122 | 223 | 1929 | 6215 | 75000 | 0 | 0.000 | 91.5 | 17.4 |
| 5 | no mirror | 125 | 188 | 1068 | 7082 | 75000 | 0 | 0.000 | 95.1 | 17.1 |
| 6 | no mirror | 126 | 199 | 916 | 5052 | 75000 | 0 | 0.000 | 96.9 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 124 | 189 | 816 | 92.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
