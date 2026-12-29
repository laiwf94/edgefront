| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 182 | 589 | 3436 | 75000 | 0 | 0.000 | 92.4 | 17.5 |
| 2 | no mirror | 117 | 187 | 431 | 1939 | 75000 | 0 | 0.000 | 90.3 | 17.0 |
| 3 | no mirror | 127 | 1357 | 39256 | 52528 | 75000 | 0 | 0.000 | 97.5 | 17.6 |
| 4 | no mirror | 132 | 252 | 504 | 1999 | 75000 | 0 | 0.000 | 100.5 | 17.4 |
| 5 | no mirror | 129 | 240 | 640 | 3789 | 75000 | 0 | 0.000 | 95.7 | 16.1 |
| 6 | no mirror | 124 | 240 | 987 | 4517 | 75000 | 0 | 0.000 | 97.9 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 125 | 240 | 614 | 96.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
