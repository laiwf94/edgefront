round 1 no mirror: p50 110 us, p99 180 us, p99.9 1457 us, 0 failed, 0.000 copies per request
round 1 fast shadow, 100%: p50 124 us, p99 213 us, p99.9 781 us, 0 failed, 1.000 copies per request
round 2 fast shadow, 100%: p50 123 us, p99 225 us, p99.9 876 us, 0 failed, 1.000 copies per request
round 2 no mirror: p50 129 us, p99 234 us, p99.9 1215 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 125 us, p99 249 us, p99.9 1360 us, 0 failed, 0.000 copies per request
round 3 fast shadow, 100%: p50 123 us, p99 215 us, p99.9 867 us, 0 failed, 1.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 110 | 180 | 1457 | 4727 | 75000 | 0 | 0.000 | 78.4 | 17.7 |
| 1 | fast shadow, 100% | 124 | 213 | 781 | 2773 | 75000 | 0 | 1.000 | 104.0 | 18.9 |
| 2 | fast shadow, 100% | 123 | 225 | 876 | 3022 | 75000 | 0 | 1.000 | 108.1 | 19.2 |
| 2 | no mirror | 129 | 234 | 1215 | 3505 | 75000 | 0 | 0.000 | 97.9 | 16.9 |
| 3 | no mirror | 125 | 249 | 1360 | 4633 | 75000 | 0 | 0.000 | 89.6 | 17.6 |
| 3 | fast shadow, 100% | 123 | 215 | 867 | 2230 | 75000 | 0 | 1.000 | 113.3 | 18.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 125 | 234 | 1360 | 89.6 | 0.000 | +0.00% (+0.00%, +0.00%) | - | +0.00% |
| fast shadow, 100% | 123 | 215 | 867 | 108.1 | 1.000 | -4.09% (-13.92%, +18.16%) | - | -8.52% |
