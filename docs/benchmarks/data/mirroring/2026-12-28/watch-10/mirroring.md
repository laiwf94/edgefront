| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 107 | 153 | 347 | 1904 | 75000 | 0 | 0.000 | 80.8 | 16.9 |
| 2 | no mirror | 106 | 152 | 354 | 4161 | 75000 | 0 | 0.000 | 80.1 | 17.6 |
| 3 | no mirror | 113 | 184 | 486 | 3250 | 75000 | 0 | 0.000 | 86.5 | 17.6 |
| 4 | no mirror | 115 | 193 | 1176 | 6092 | 75000 | 0 | 0.000 | 88.1 | 17.3 |
| 5 | no mirror | 109 | 168 | 328 | 1394 | 75000 | 0 | 0.000 | 84.8 | 17.1 |
| 6 | no mirror | 106 | 140 | 199 | 803 | 75000 | 0 | 0.000 | 78.8 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 108 | 161 | 350 | 82.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
