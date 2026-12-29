| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 241 | 712 | 2858 | 75000 | 0 | 0.000 | 88.0 | 16.6 |
| 2 | no mirror | 120 | 187 | 400 | 2507 | 75000 | 0 | 0.000 | 89.2 | 16.6 |
| 3 | no mirror | 121 | 195 | 778 | 1844 | 75000 | 0 | 0.000 | 89.6 | 17.8 |
| 4 | no mirror | 119 | 187 | 502 | 3721 | 75000 | 0 | 0.000 | 91.6 | 17.6 |
| 5 | no mirror | 119 | 179 | 458 | 3219 | 75000 | 0 | 0.000 | 91.2 | 17.3 |
| 6 | no mirror | 119 | 181 | 478 | 2026 | 75000 | 0 | 0.000 | 91.5 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 119 | 187 | 490 | 90.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
