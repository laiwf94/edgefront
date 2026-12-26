| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 102 | 153 | 286 | 1893 | 75000 | 0 | 0.000 | 70.9 | 16.9 |
| 2 | no mirror | 100 | 146 | 256 | 854 | 75000 | 0 | 0.000 | 69.3 | 17.2 |
| 3 | no mirror | 100 | 147 | 284 | 1732 | 75000 | 0 | 0.000 | 69.6 | 17.0 |
| 4 | no mirror | 100 | 137 | 287 | 3092 | 75000 | 0 | 0.000 | 67.6 | 17.1 |
| 5 | no mirror | 100 | 186 | 1187 | 4332 | 75000 | 0 | 0.000 | 70.0 | 17.0 |
| 6 | no mirror | 99 | 138 | 280 | 2902 | 75000 | 0 | 0.000 | 69.1 | 16.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 100 | 146 | 285 | 69.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
