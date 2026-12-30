| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 129 | 301 | 21545 | 34937 | 75000 | 0 | 0.000 | 96.4 | 17.8 |
| 2 | no mirror | 125 | 193 | 538 | 2677 | 75000 | 0 | 0.000 | 92.9 | 16.9 |
| 3 | no mirror | 125 | 183 | 428 | 1599 | 75000 | 0 | 0.000 | 94.3 | 17.2 |
| 4 | no mirror | 125 | 235 | 1735 | 9054 | 75000 | 0 | 0.000 | 96.3 | 17.3 |
| 5 | no mirror | 125 | 216 | 761 | 4082 | 75000 | 0 | 0.000 | 92.5 | 17.1 |
| 6 | no mirror | 126 | 232 | 1730 | 4335 | 75000 | 0 | 0.000 | 94.5 | 16.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 125 | 224 | 1245 | 94.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
