| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 204 | 741 | 3008 | 75000 | 0 | 0.000 | 95.5 | 17.3 |
| 2 | no mirror | 128 | 231 | 664 | 3004 | 75000 | 0 | 0.000 | 96.0 | 17.0 |
| 3 | no mirror | 123 | 198 | 767 | 3263 | 75000 | 0 | 0.000 | 93.3 | 16.7 |
| 4 | no mirror | 123 | 205 | 878 | 3980 | 75000 | 0 | 0.000 | 93.2 | 16.8 |
| 5 | no mirror | 123 | 219 | 1105 | 5137 | 75000 | 0 | 0.000 | 94.5 | 17.7 |
| 6 | no mirror | 119 | 199 | 836 | 3960 | 75000 | 0 | 0.000 | 90.8 | 17.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 204 | 802 | 93.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
