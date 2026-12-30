| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 127 | 246 | 744 | 4354 | 75000 | 0 | 0.000 | 94.1 | 17.3 |
| 2 | no mirror | 128 | 224 | 566 | 3607 | 75000 | 0 | 0.000 | 95.1 | 17.0 |
| 3 | no mirror | 138 | 361 | 5906 | 18229 | 75000 | 0 | 0.000 | 104.3 | 17.2 |
| 4 | no mirror | 135 | 361 | 3621 | 11900 | 75000 | 0 | 0.000 | 101.7 | 17.2 |
| 5 | no mirror | 121 | 212 | 877 | 2755 | 75000 | 0 | 0.000 | 91.9 | 17.4 |
| 6 | no mirror | 119 | 275 | 1015 | 4501 | 75000 | 0 | 0.000 | 89.5 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 127 | 261 | 946 | 94.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
