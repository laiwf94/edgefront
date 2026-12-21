round 1 no mirror: p50 117 us, p99 205 us, p99.9 593 us, 0 failed, 0.000 copies per request
round 1 fast shadow, 100%: p50 105 us, p99 163 us, p99.9 701 us, 0 failed, 1.000 copies per request
round 2 fast shadow, 100%: p50 116 us, p99 197 us, p99.9 1154 us, 0 failed, 1.000 copies per request
round 2 no mirror: p50 111 us, p99 175 us, p99.9 426 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 113 us, p99 178 us, p99.9 911 us, 0 failed, 0.000 copies per request
round 3 fast shadow, 100%: p50 121 us, p99 198 us, p99.9 1145 us, 0 failed, 1.000 copies per request
round 4 fast shadow, 100%: p50 126 us, p99 198 us, p99.9 1006 us, 0 failed, 1.000 copies per request
round 4 no mirror: p50 121 us, p99 195 us, p99.9 646 us, 0 failed, 0.000 copies per request
round 5 no mirror: p50 120 us, p99 230 us, p99.9 869 us, 0 failed, 0.000 copies per request
round 5 fast shadow, 100%: p50 123 us, p99 219 us, p99.9 882 us, 0 failed, 1.000 copies per request
round 6 fast shadow, 100%: p50 116 us, p99 195 us, p99.9 924 us, 0 failed, 1.000 copies per request
round 6 no mirror: p50 119 us, p99 176 us, p99.9 401 us, 0 failed, 0.000 copies per request
round 7 no mirror: p50 110 us, p99 171 us, p99.9 510 us, 0 failed, 0.000 copies per request
round 7 fast shadow, 100%: p50 117 us, p99 223 us, p99.9 974 us, 0 failed, 1.000 copies per request
round 8 fast shadow, 100%: p50 118 us, p99 219 us, p99.9 751 us, 0 failed, 1.000 copies per request
round 8 no mirror: p50 117 us, p99 433 us, p99.9 1439 us, 0 failed, 0.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 117 | 205 | 593 | 3073 | 75000 | 0 | 0.000 | 88.7 | 17.2 |
| 1 | fast shadow, 100% | 105 | 163 | 701 | 2906 | 75000 | 0 | 1.000 | 87.2 | 19.0 |
| 2 | fast shadow, 100% | 116 | 197 | 1154 | 3801 | 75000 | 0 | 1.000 | 95.5 | 19.2 |
| 2 | no mirror | 111 | 175 | 426 | 2244 | 75000 | 0 | 0.000 | 77.6 | 17.0 |
| 3 | no mirror | 113 | 178 | 911 | 4718 | 75000 | 0 | 0.000 | 80.8 | 17.3 |
| 3 | fast shadow, 100% | 121 | 198 | 1145 | 3689 | 75000 | 0 | 1.000 | 104.8 | 19.4 |
| 4 | fast shadow, 100% | 126 | 198 | 1006 | 2845 | 75000 | 0 | 1.000 | 108.7 | 18.9 |
| 4 | no mirror | 121 | 195 | 646 | 2935 | 75000 | 0 | 0.000 | 88.9 | 17.2 |
| 5 | no mirror | 120 | 230 | 869 | 4358 | 75000 | 0 | 0.000 | 89.2 | 17.0 |
| 5 | fast shadow, 100% | 123 | 219 | 882 | 3228 | 75000 | 0 | 1.000 | 106.3 | 19.3 |
| 6 | fast shadow, 100% | 116 | 195 | 924 | 4654 | 75000 | 0 | 1.000 | 95.9 | 19.4 |
| 6 | no mirror | 119 | 176 | 401 | 2499 | 75000 | 0 | 0.000 | 83.6 | 16.7 |
| 7 | no mirror | 110 | 171 | 510 | 1544 | 75000 | 0 | 0.000 | 76.9 | 17.0 |
| 7 | fast shadow, 100% | 117 | 223 | 974 | 2617 | 75000 | 0 | 1.000 | 100.5 | 19.1 |
| 8 | fast shadow, 100% | 118 | 219 | 751 | 2067 | 75000 | 0 | 1.000 | 105.5 | 18.8 |
| 8 | no mirror | 117 | 433 | 1439 | 2954 | 75000 | 0 | 0.000 | 83.7 | 16.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 117 | 186 | 620 | 83.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (99.2%) | +0.00% |
| fast shadow, 100% | 118 | 198 | 949 | 102.7 | 1.000 | +6.12% (-49.47%, +30.34%) | -49.47% to +30.34% (99.2%) | +6.18% |
