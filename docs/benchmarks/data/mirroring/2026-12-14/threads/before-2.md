round 1 no mirror: p50 115 us, p99 193 us, p99.9 1006 us, 0 failed, 0.000 copies per request
round 1 fast shadow, 100%: p50 119 us, p99 222 us, p99.9 1681 us, 0 failed, 1.000 copies per request
round 2 fast shadow, 100%: p50 113 us, p99 169 us, p99.9 1027 us, 0 failed, 1.000 copies per request
round 2 no mirror: p50 111 us, p99 173 us, p99.9 1077 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 118 us, p99 204 us, p99.9 1726 us, 0 failed, 0.000 copies per request
round 3 fast shadow, 100%: p50 123 us, p99 195 us, p99.9 632 us, 0 failed, 1.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 115 | 193 | 1006 | 3191 | 75000 | 0 | 0.000 | 80.0 | 16.6 |
| 1 | fast shadow, 100% | 119 | 222 | 1681 | 3993 | 75000 | 0 | 1.000 | 98.4 | 19.4 |
| 2 | fast shadow, 100% | 113 | 169 | 1027 | 4487 | 75000 | 0 | 1.000 | 92.9 | 18.9 |
| 2 | no mirror | 111 | 173 | 1077 | 3795 | 75000 | 0 | 0.000 | 77.3 | 17.5 |
| 3 | no mirror | 118 | 204 | 1726 | 4747 | 75000 | 0 | 0.000 | 82.0 | 17.7 |
| 3 | fast shadow, 100% | 123 | 195 | 632 | 4193 | 75000 | 0 | 1.000 | 95.3 | 19.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 115 | 193 | 1077 | 80.0 | 0.000 | +0.00% (+0.00%, +0.00%) | - | +0.00% |
| fast shadow, 100% | 119 | 195 | 1027 | 95.3 | 1.000 | -2.44% (-4.21%, +14.70%) | - | +1.06% |
