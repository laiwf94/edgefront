round 1 no mirror: p50 119 us, p99 212 us, p99.9 1181 us, 0 failed, 0.000 copies per request
round 2 no mirror: p50 119 us, p99 209 us, p99.9 849 us, 0 failed, 0.000 copies per request
round 3 no mirror: p50 122 us, p99 238 us, p99.9 721 us, 0 failed, 0.000 copies per request
round 4 no mirror: p50 109 us, p99 168 us, p99.9 687 us, 0 failed, 0.000 copies per request
round 5 no mirror: p50 113 us, p99 184 us, p99.9 679 us, 0 failed, 0.000 copies per request
round 6 no mirror: p50 107 us, p99 177 us, p99.9 865 us, 0 failed, 0.000 copies per request
| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 212 | 1181 | 3529 | 75000 | 0 | 0.000 | 85.2 | 16.9 |
| 2 | no mirror | 119 | 209 | 849 | 4199 | 75000 | 0 | 0.000 | 87.7 | 16.6 |
| 3 | no mirror | 122 | 238 | 721 | 3293 | 75000 | 0 | 0.000 | 87.7 | 17.4 |
| 4 | no mirror | 109 | 168 | 687 | 2795 | 75000 | 0 | 0.000 | 78.7 | 17.2 |
| 5 | no mirror | 113 | 184 | 679 | 2855 | 75000 | 0 | 0.000 | 76.5 | 17.1 |
| 6 | no mirror | 107 | 177 | 865 | 4720 | 75000 | 0 | 0.000 | 76.5 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 196 | 785 | 81.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
