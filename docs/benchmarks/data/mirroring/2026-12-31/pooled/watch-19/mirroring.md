| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 104 | 239 | 518 | 1748 | 75000 | 0 | 0.000 | 74.3 | 17.2 |
| 2 | no mirror | 104 | 181 | 404 | 1308 | 75000 | 0 | 0.000 | 72.7 | 17.1 |
| 3 | no mirror | 113 | 233 | 779 | 4337 | 75000 | 0 | 0.000 | 79.9 | 17.4 |
| 4 | no mirror | 110 | 268 | 687 | 2349 | 75000 | 0 | 0.000 | 80.3 | 17.3 |
| 5 | no mirror | 109 | 198 | 488 | 3540 | 75000 | 0 | 0.000 | 75.2 | 16.1 |
| 6 | no mirror | 111 | 230 | 664 | 4272 | 75000 | 0 | 0.000 | 77.7 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 110 | 232 | 591 | 76.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
