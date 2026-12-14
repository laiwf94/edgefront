round 1 no mirror: p50 112 us, p99 189 us, p99.9 730 us, 0 failed, 0.000 copies per request
round 1 fast shadow, 100%: p50 116 us, p99 199 us, p99.9 1027 us, 0 failed, 1.000 copies per request
round 2 fast shadow, 100%: p50 125 us, p99 248 us, p99.9 1113 us, 0 failed, 1.000 copies per request
round 2 no mirror: p50 120 us, p99 196 us, p99.9 718 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 121 us, p99 207 us, p99.9 1049 us, 0 failed, 0.000 copies per request
round 3 fast shadow, 100%: p50 114 us, p99 187 us, p99.9 742 us, 0 failed, 1.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 112 | 189 | 730 | 3271 | 75000 | 0 | 0.000 | 81.5 | 17.3 |
| 1 | fast shadow, 100% | 116 | 199 | 1027 | 4680 | 75000 | 0 | 1.000 | 100.4 | 20.0 |
| 2 | fast shadow, 100% | 125 | 248 | 1113 | 4146 | 75000 | 0 | 1.000 | 108.5 | 21.6 |
| 2 | no mirror | 120 | 196 | 718 | 3382 | 75000 | 0 | 0.000 | 80.4 | 17.5 |
| 3 | no mirror | 121 | 207 | 1049 | 2816 | 75000 | 0 | 0.000 | 81.5 | 15.9 |
| 3 | fast shadow, 100% | 114 | 187 | 742 | 3106 | 75000 | 0 | 1.000 | 94.8 | 20.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 196 | 730 | 81.5 | 0.000 | +0.00% (+0.00%, +0.00%) | - | +0.00% |
| fast shadow, 100% | 116 | 199 | 1027 | 100.4 | 1.000 | +5.43% (-9.58%, +26.19%) | - | +1.17% |
