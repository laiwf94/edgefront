round 1 no mirror: p50 99 us, p99 147 us, p99.9 1664 us, 0 failed, 0.000 copies per request
round 1 fast shadow, 100%: p50 103 us, p99 161 us, p99.9 2032 us, 0 failed, 1.000 copies per request
round 2 fast shadow, 100%: p50 108 us, p99 161 us, p99.9 1147 us, 0 failed, 1.000 copies per request
round 2 no mirror: p50 104 us, p99 156 us, p99.9 798 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 109 us, p99 171 us, p99.9 2279 us, 0 failed, 0.000 copies per request
round 3 fast shadow, 100%: p50 105 us, p99 158 us, p99.9 1019 us, 0 failed, 1.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 99 | 147 | 1664 | 4747 | 75000 | 0 | 0.000 | 71.2 | 14.6 |
| 1 | fast shadow, 100% | 103 | 161 | 2032 | 4205 | 75000 | 0 | 1.000 | 89.3 | 17.8 |
| 2 | fast shadow, 100% | 108 | 161 | 1147 | 3575 | 75000 | 0 | 1.000 | 93.6 | 17.3 |
| 2 | no mirror | 104 | 156 | 798 | 2259 | 75000 | 0 | 0.000 | 78.3 | 14.9 |
| 3 | no mirror | 109 | 171 | 2279 | 4052 | 75000 | 0 | 0.000 | 80.5 | 15.1 |
| 3 | fast shadow, 100% | 105 | 158 | 1019 | 3302 | 75000 | 0 | 1.000 | 90.7 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 104 | 156 | 1664 | 78.3 | 0.000 | +0.00% (+0.00%, +0.00%) | - | +0.00% |
| fast shadow, 100% | 105 | 161 | 1147 | 90.7 | 1.000 | +3.04% (-7.93%, +10.13%) | - | +3.04% |
