| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 129 | 237 | 1530 | 4642 | 75000 | 0 | 0.000 | 94.3 | 17.2 |
| 2 | no mirror | 155 | 421 | 3105 | 6189 | 75000 | 0 | 0.000 | 116.0 | 16.9 |
| 3 | no mirror | 122 | 217 | 931 | 4911 | 75000 | 0 | 0.000 | 91.5 | 16.8 |
| 4 | no mirror | 127 | 203 | 301 | 2311 | 75000 | 0 | 0.000 | 96.3 | 16.8 |
| 5 | no mirror | 127 | 226 | 938 | 4351 | 75000 | 0 | 0.000 | 95.2 | 17.0 |
| 6 | no mirror | 130 | 249 | 969 | 3451 | 75000 | 0 | 0.000 | 95.2 | 16.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 128 | 232 | 954 | 95.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
