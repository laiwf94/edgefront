| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 126 | 196 | 405 | 1094 | 75000 | 0 | 0.000 | 95.2 | 16.8 |
| 2 | no mirror | 129 | 238 | 2554 | 11704 | 75000 | 0 | 0.000 | 97.2 | 17.4 |
| 3 | no mirror | 123 | 219 | 1205 | 4087 | 75000 | 0 | 0.000 | 93.6 | 16.8 |
| 4 | no mirror | 136 | 231 | 476 | 3557 | 75000 | 0 | 0.000 | 102.7 | 16.7 |
| 5 | no mirror | 128 | 194 | 475 | 1925 | 75000 | 0 | 0.000 | 95.9 | 17.1 |
| 6 | no mirror | 127 | 202 | 705 | 4149 | 75000 | 0 | 0.000 | 95.1 | 16.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 127 | 211 | 590 | 95.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
