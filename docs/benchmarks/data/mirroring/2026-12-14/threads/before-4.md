round 1 no mirror: p50 120 us, p99 204 us, p99.9 967 us, 0 failed, 0.000 copies per request
round 1 fast shadow, 100%: p50 113 us, p99 175 us, p99.9 515 us, 0 failed, 1.000 copies per request
round 2 fast shadow, 100%: p50 116 us, p99 187 us, p99.9 906 us, 0 failed, 1.000 copies per request
round 2 no mirror: p50 115 us, p99 196 us, p99.9 1001 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 122 us, p99 214 us, p99.9 755 us, 0 failed, 0.000 copies per request
round 3 fast shadow, 100%: p50 118 us, p99 197 us, p99.9 1439 us, 0 failed, 1.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 204 | 967 | 3352 | 75000 | 0 | 0.000 | 89.3 | 17.2 |
| 1 | fast shadow, 100% | 113 | 175 | 515 | 3094 | 75000 | 0 | 1.000 | 95.1 | 20.2 |
| 2 | fast shadow, 100% | 116 | 187 | 906 | 2910 | 75000 | 0 | 1.000 | 105.6 | 20.3 |
| 2 | no mirror | 115 | 196 | 1001 | 3431 | 75000 | 0 | 0.000 | 84.4 | 17.8 |
| 3 | no mirror | 122 | 214 | 755 | 2725 | 75000 | 0 | 0.000 | 89.7 | 17.2 |
| 3 | fast shadow, 100% | 118 | 197 | 1439 | 7553 | 75000 | 0 | 1.000 | 99.7 | 20.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 204 | 967 | 89.3 | 0.000 | +0.00% (+0.00%, +0.00%) | - | +0.00% |
| fast shadow, 100% | 116 | 187 | 906 | 99.7 | 1.000 | -7.96% (-13.96%, -4.64%) | - | -8.30% |
