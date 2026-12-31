| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 111 | 221 | 534 | 3716 | 75000 | 0 | 0.000 | 79.9 | 17.4 |
| 2 | no mirror | 106 | 234 | 530 | 1789 | 75000 | 0 | 0.000 | 77.2 | 17.2 |
| 3 | no mirror | 112 | 193 | 419 | 2260 | 75000 | 0 | 0.000 | 79.5 | 16.3 |
| 4 | no mirror | 108 | 212 | 707 | 4124 | 75000 | 0 | 0.000 | 76.9 | 16.5 |
| 5 | no mirror | 111 | 286 | 716 | 4208 | 75000 | 0 | 0.000 | 78.4 | 17.3 |
| 6 | no mirror | 107 | 228 | 535 | 1674 | 75000 | 0 | 0.000 | 77.2 | 16.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 110 | 225 | 534 | 77.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
