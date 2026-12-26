| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 126 | 192 | 724 | 3149 | 75000 | 0 | 0.000 | 95.5 | 15.1 |
| 2 | no mirror | 124 | 177 | 429 | 2244 | 75000 | 0 | 0.000 | 93.9 | 15.9 |
| 3 | no mirror | 135 | 399 | 2026 | 6135 | 75000 | 0 | 0.000 | 108.5 | 15.8 |
| 4 | no mirror | 129 | 368 | 1006 | 4973 | 75000 | 0 | 0.000 | 100.9 | 16.0 |
| 5 | no mirror | 127 | 188 | 685 | 3180 | 75000 | 0 | 0.000 | 97.5 | 16.3 |
| 6 | no mirror | 125 | 187 | 449 | 3896 | 75000 | 0 | 0.000 | 94.0 | 16.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 127 | 190 | 705 | 96.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
