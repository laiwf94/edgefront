| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 125 | 221 | 387 | 1474 | 75000 | 0 | 0.000 | 94.9 | 17.3 |
| 2 | no mirror | 122 | 205 | 740 | 4174 | 75000 | 0 | 0.000 | 93.6 | 16.4 |
| 3 | no mirror | 120 | 188 | 986 | 7382 | 75000 | 0 | 0.000 | 90.7 | 17.8 |
| 4 | no mirror | 123 | 220 | 1128 | 4173 | 75000 | 0 | 0.000 | 92.4 | 17.2 |
| 5 | no mirror | 122 | 300 | 2337 | 4092 | 75000 | 0 | 0.000 | 93.1 | 17.4 |
| 6 | no mirror | 126 | 228 | 703 | 2124 | 75000 | 0 | 0.000 | 96.1 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 220 | 863 | 93.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
