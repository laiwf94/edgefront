round 1 no mirror: p50 113 us, p99 181 us, p99.9 1024 us, 0 failed, 0.000 copies per request
round 1 fast shadow, 100%: p50 112 us, p99 180 us, p99.9 303 us, 0 failed, 1.000 copies per request
round 2 fast shadow, 100%: p50 116 us, p99 215 us, p99.9 1058 us, 0 failed, 1.000 copies per request
round 2 no mirror: p50 118 us, p99 210 us, p99.9 1007 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 111 us, p99 178 us, p99.9 828 us, 0 failed, 0.000 copies per request
round 3 fast shadow, 100%: p50 119 us, p99 284 us, p99.9 1919 us, 0 failed, 1.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 113 | 181 | 1024 | 3902 | 75000 | 0 | 0.000 | 76.5 | 17.8 |
| 1 | fast shadow, 100% | 112 | 180 | 303 | 2357 | 75000 | 0 | 1.000 | 91.9 | 21.0 |
| 2 | fast shadow, 100% | 116 | 215 | 1058 | 2832 | 75000 | 0 | 1.000 | 95.3 | 20.9 |
| 2 | no mirror | 118 | 210 | 1007 | 2947 | 75000 | 0 | 0.000 | 79.1 | 17.3 |
| 3 | no mirror | 111 | 178 | 828 | 3608 | 75000 | 0 | 0.000 | 77.2 | 17.4 |
| 3 | fast shadow, 100% | 119 | 284 | 1919 | 5670 | 75000 | 0 | 1.000 | 100.9 | 21.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 113 | 181 | 1007 | 77.2 | 0.000 | +0.00% (+0.00%, +0.00%) | - | +0.00% |
| fast shadow, 100% | 116 | 215 | 1058 | 95.3 | 1.000 | +2.13% (-0.78%, +59.68%) | - | +18.36% |
