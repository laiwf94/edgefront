round 1 no mirror: p50 96 us, p99 132 us, p99.9 176 us, 0 failed, 0.000 copies per request
round 2 no mirror: p50 96 us, p99 131 us, p99.9 184 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 100 us, p99 142 us, p99.9 186 us, 0 failed, 0.000 copies per request
round 4 no mirror: p50 104 us, p99 150 us, p99.9 219 us, 0 failed, 0.000 copies per request
round 5 no mirror: p50 99 us, p99 135 us, p99.9 224 us, 0 failed, 0.000 copies per request
round 6 no mirror: p50 100 us, p99 165 us, p99.9 953 us, 0 failed, 0.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 96 | 132 | 176 | 614 | 75000 | 0 | 0.000 | 67.7 | 16.8 |
| 2 | no mirror | 96 | 131 | 184 | 1303 | 75000 | 0 | 0.000 | 67.5 | 16.6 |
| 3 | no mirror | 100 | 142 | 186 | 1091 | 75000 | 0 | 0.000 | 71.2 | 17.0 |
| 4 | no mirror | 104 | 150 | 219 | 748 | 75000 | 0 | 0.000 | 73.1 | 17.0 |
| 5 | no mirror | 99 | 135 | 224 | 1768 | 75000 | 0 | 0.000 | 69.6 | 17.4 |
| 6 | no mirror | 100 | 165 | 953 | 3933 | 75000 | 0 | 0.000 | 70.8 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 99 | 138 | 202 | 70.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
