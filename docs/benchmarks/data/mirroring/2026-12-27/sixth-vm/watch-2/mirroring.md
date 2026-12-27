| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 82 | 146 | 415 | 2299 | 75000 | 0 | 0.000 | 63.2 | 17.0 |
| 2 | no mirror | 89 | 142 | 390 | 3822 | 75000 | 0 | 0.000 | 65.9 | 16.8 |
| 3 | no mirror | 87 | 144 | 441 | 1630 | 75000 | 0 | 0.000 | 64.5 | 17.5 |
| 4 | no mirror | 84 | 115 | 197 | 1976 | 75000 | 0 | 0.000 | 64.3 | 17.6 |
| 5 | no mirror | 88 | 128 | 358 | 1215 | 75000 | 0 | 0.000 | 65.3 | 17.4 |
| 6 | no mirror | 85 | 120 | 269 | 2179 | 75000 | 0 | 0.000 | 64.3 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 86 | 135 | 374 | 64.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
