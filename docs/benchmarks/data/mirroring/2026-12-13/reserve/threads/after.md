round 1 no mirror: p50 102 us, p99 165 us, p99.9 1113 us, 0 failed, 0.000 copies per request
round 1 fast shadow, 100%: p50 105 us, p99 142 us, p99.9 478 us, 0 failed, 1.000 copies per request
round 2 fast shadow, 100%: p50 113 us, p99 193 us, p99.9 1096 us, 0 failed, 1.000 copies per request
round 2 no mirror: p50 111 us, p99 181 us, p99.9 1007 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 103 us, p99 152 us, p99.9 783 us, 0 failed, 0.000 copies per request
round 3 fast shadow, 100%: p50 106 us, p99 153 us, p99.9 1011 us, 0 failed, 1.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 102 | 165 | 1113 | 5024 | 75000 | 0 | 0.000 | 76.0 | 14.4 |
| 1 | fast shadow, 100% | 105 | 142 | 478 | 1468 | 75000 | 0 | 1.000 | 86.5 | 18.2 |
| 2 | fast shadow, 100% | 113 | 193 | 1096 | 2440 | 75000 | 0 | 1.000 | 98.4 | 17.6 |
| 2 | no mirror | 111 | 181 | 1007 | 2983 | 75000 | 0 | 0.000 | 81.9 | 14.7 |
| 3 | no mirror | 103 | 152 | 783 | 2023 | 75000 | 0 | 0.000 | 76.9 | 14.6 |
| 3 | fast shadow, 100% | 106 | 153 | 1011 | 3145 | 75000 | 0 | 1.000 | 88.1 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 103 | 165 | 1007 | 76.9 | 0.000 | +0.00% (+0.00%, +0.00%) | - | +0.00% |
| fast shadow, 100% | 106 | 153 | 1011 | 88.1 | 1.000 | +0.76% (-13.83%, +6.58%) | - | -7.07% |
