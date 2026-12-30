| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 127 | 303 | 2218 | 5697 | 75000 | 0 | 0.000 | 94.5 | 17.2 |
| 2 | no mirror | 126 | 232 | 1069 | 3787 | 75000 | 0 | 0.000 | 95.5 | 16.9 |
| 3 | no mirror | 125 | 213 | 456 | 2236 | 75000 | 0 | 0.000 | 92.9 | 17.5 |
| 4 | no mirror | 130 | 277 | 1603 | 10086 | 75000 | 0 | 0.000 | 93.1 | 17.4 |
| 5 | no mirror | 129 | 219 | 866 | 3770 | 75000 | 0 | 0.000 | 96.3 | 17.3 |
| 6 | no mirror | 122 | 209 | 580 | 3114 | 75000 | 0 | 0.000 | 93.6 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 127 | 226 | 968 | 94.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
