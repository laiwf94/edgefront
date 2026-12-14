round 1 no mirror: p50 108 us, p99 180 us, p99.9 883 us, 0 failed, 0.000 copies per request
round 1 fast shadow, 100%: p50 116 us, p99 205 us, p99.9 1078 us, 0 failed, 1.000 copies per request
round 2 fast shadow, 100%: p50 115 us, p99 207 us, p99.9 1332 us, 0 failed, 1.000 copies per request
round 2 no mirror: p50 110 us, p99 179 us, p99.9 1129 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 131 us, p99 374 us, p99.9 1554 us, 0 failed, 0.000 copies per request
round 3 fast shadow, 100%: p50 111 us, p99 242 us, p99.9 2072 us, 0 failed, 1.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 108 | 180 | 883 | 4344 | 75000 | 0 | 0.000 | 81.2 | 16.5 |
| 1 | fast shadow, 100% | 116 | 205 | 1078 | 3449 | 75000 | 0 | 1.000 | 97.6 | 21.0 |
| 2 | fast shadow, 100% | 115 | 207 | 1332 | 4356 | 75000 | 0 | 1.000 | 97.6 | 20.9 |
| 2 | no mirror | 110 | 179 | 1129 | 3793 | 75000 | 0 | 0.000 | 80.4 | 17.4 |
| 3 | no mirror | 131 | 374 | 1554 | 3983 | 75000 | 0 | 0.000 | 93.5 | 17.7 |
| 3 | fast shadow, 100% | 111 | 242 | 2072 | 4085 | 75000 | 0 | 1.000 | 92.9 | 21.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 110 | 180 | 1129 | 81.2 | 0.000 | +0.00% (+0.00%, +0.00%) | - | +0.00% |
| fast shadow, 100% | 115 | 207 | 1332 | 97.6 | 1.000 | +13.66% (-35.20%, +15.57%) | - | +15.08% |
