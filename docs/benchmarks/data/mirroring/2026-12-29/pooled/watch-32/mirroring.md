| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 184 | 412 | 2593 | 75000 | 0 | 0.000 | 94.9 | 16.8 |
| 2 | no mirror | 127 | 258 | 1551 | 9554 | 75000 | 0 | 0.000 | 99.6 | 17.4 |
| 3 | no mirror | 121 | 242 | 1572 | 3961 | 75000 | 0 | 0.000 | 96.1 | 17.0 |
| 4 | no mirror | 124 | 239 | 795 | 4108 | 75000 | 0 | 0.000 | 94.0 | 17.3 |
| 5 | no mirror | 122 | 229 | 1654 | 5129 | 75000 | 0 | 0.000 | 94.5 | 17.7 |
| 6 | no mirror | 124 | 240 | 793 | 3367 | 75000 | 0 | 0.000 | 98.8 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 240 | 1173 | 95.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
