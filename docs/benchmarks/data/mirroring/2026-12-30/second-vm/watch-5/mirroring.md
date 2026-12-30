| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 176 | 392 | 1605 | 75000 | 0 | 0.000 | 90.1 | 17.2 |
| 2 | no mirror | 120 | 183 | 519 | 1873 | 75000 | 0 | 0.000 | 90.4 | 17.1 |
| 3 | no mirror | 122 | 196 | 1051 | 3616 | 75000 | 0 | 0.000 | 93.6 | 17.2 |
| 4 | no mirror | 120 | 181 | 543 | 2026 | 75000 | 0 | 0.000 | 90.7 | 17.2 |
| 5 | no mirror | 123 | 189 | 527 | 1740 | 75000 | 0 | 0.000 | 91.7 | 16.5 |
| 6 | no mirror | 124 | 208 | 847 | 2886 | 75000 | 0 | 0.000 | 95.7 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 186 | 535 | 91.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
