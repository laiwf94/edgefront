round 1 no mirror: p50 116 us, p99 350 us, p99.9 2529 us, 0 failed, 0.000 copies per request
round 1 fast shadow, 100%: p50 110 us, p99 183 us, p99.9 1620 us, 0 failed, 1.000 copies per request
round 2 fast shadow, 100%: p50 109 us, p99 181 us, p99.9 1074 us, 0 failed, 1.000 copies per request
round 2 no mirror: p50 110 us, p99 203 us, p99.9 1553 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 120 us, p99 238 us, p99.9 1835 us, 0 failed, 0.000 copies per request
round 3 fast shadow, 100%: p50 127 us, p99 342 us, p99.9 1951 us, 0 failed, 1.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 350 | 2529 | 7032 | 75000 | 0 | 0.000 | 90.0 | 17.7 |
| 1 | fast shadow, 100% | 110 | 183 | 1620 | 6089 | 75000 | 0 | 1.000 | 94.9 | 18.9 |
| 2 | fast shadow, 100% | 109 | 181 | 1074 | 3365 | 75000 | 0 | 1.000 | 90.1 | 19.4 |
| 2 | no mirror | 110 | 203 | 1553 | 4351 | 75000 | 0 | 0.000 | 76.4 | 17.7 |
| 3 | no mirror | 120 | 238 | 1835 | 6768 | 75000 | 0 | 0.000 | 86.0 | 17.3 |
| 3 | fast shadow, 100% | 127 | 342 | 1951 | 5415 | 75000 | 0 | 1.000 | 111.2 | 19.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 238 | 1835 | 86.0 | 0.000 | +0.00% (+0.00%, +0.00%) | - | +0.00% |
| fast shadow, 100% | 110 | 183 | 1620 | 94.9 | 1.000 | -11.03% (-47.88%, +43.75%) | - | -23.11% |
