| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 106 | 219 | 539 | 2088 | 75000 | 0 | 0.000 | 72.3 | 17.4 |
| 2 | no mirror | 101 | 220 | 526 | 1228 | 75000 | 0 | 0.000 | 77.6 | 16.9 |
| 3 | no mirror | 104 | 262 | 724 | 3723 | 75000 | 0 | 0.000 | 75.2 | 17.2 |
| 4 | no mirror | 105 | 238 | 604 | 1585 | 75000 | 0 | 0.000 | 75.5 | 17.3 |
| 5 | no mirror | 99 | 176 | 656 | 4078 | 75000 | 0 | 0.000 | 73.1 | 17.1 |
| 6 | no mirror | 107 | 244 | 753 | 2913 | 75000 | 0 | 0.000 | 80.3 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 104 | 229 | 630 | 75.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
