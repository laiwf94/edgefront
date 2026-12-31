| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 101 | 196 | 426 | 4117 | 75000 | 0 | 0.000 | 71.9 | 16.9 |
| 2 | no mirror | 99 | 151 | 296 | 1054 | 75000 | 0 | 0.000 | 71.9 | 16.9 |
| 3 | no mirror | 99 | 164 | 453 | 1391 | 75000 | 0 | 0.000 | 71.7 | 17.2 |
| 4 | no mirror | 105 | 226 | 502 | 1839 | 75000 | 0 | 0.000 | 76.4 | 17.2 |
| 5 | no mirror | 99 | 228 | 554 | 1769 | 75000 | 0 | 0.000 | 71.9 | 16.5 |
| 6 | no mirror | 101 | 186 | 429 | 1366 | 75000 | 0 | 0.000 | 72.4 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 100 | 191 | 441 | 71.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
