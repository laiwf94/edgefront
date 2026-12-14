round 1 no mirror: p50 112 us, p99 234 us, p99.9 1482 us, 0 failed, 0.000 copies per request
round 1 fast shadow, 100%: p50 115 us, p99 218 us, p99.9 1410 us, 0 failed, 1.000 copies per request
round 2 fast shadow, 100%: p50 106 us, p99 181 us, p99.9 617 us, 0 failed, 1.000 copies per request
round 2 no mirror: p50 118 us, p99 208 us, p99.9 1524 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 109 us, p99 165 us, p99.9 1480 us, 0 failed, 0.000 copies per request
round 3 fast shadow, 100%: p50 119 us, p99 261 us, p99.9 1116 us, 0 failed, 1.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 112 | 234 | 1482 | 5573 | 75000 | 0 | 0.000 | 82.1 | 17.7 |
| 1 | fast shadow, 100% | 115 | 218 | 1410 | 5323 | 75000 | 0 | 1.000 | 93.7 | 21.8 |
| 2 | fast shadow, 100% | 106 | 181 | 617 | 2612 | 75000 | 0 | 1.000 | 88.4 | 21.2 |
| 2 | no mirror | 118 | 208 | 1524 | 3413 | 75000 | 0 | 0.000 | 81.7 | 17.4 |
| 3 | no mirror | 109 | 165 | 1480 | 4951 | 75000 | 0 | 0.000 | 76.9 | 17.0 |
| 3 | fast shadow, 100% | 119 | 261 | 1116 | 3487 | 75000 | 0 | 1.000 | 104.8 | 21.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 112 | 208 | 1482 | 81.7 | 0.000 | +0.00% (+0.00%, +0.00%) | - | +0.00% |
| fast shadow, 100% | 115 | 218 | 1116 | 93.7 | 1.000 | -6.85% (-12.96%, +57.86%) | - | +4.42% |
