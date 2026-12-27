| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 89 | 123 | 226 | 1609 | 75000 | 0 | 0.000 | 68.4 | 16.8 |
| 2 | no mirror | 82 | 110 | 237 | 1307 | 75000 | 0 | 0.000 | 62.0 | 17.4 |
| 3 | no mirror | 87 | 115 | 180 | 3942 | 75000 | 0 | 0.000 | 66.0 | 16.9 |
| 4 | no mirror | 88 | 122 | 222 | 1428 | 75000 | 0 | 0.000 | 66.7 | 17.6 |
| 5 | no mirror | 88 | 124 | 362 | 4070 | 75000 | 0 | 0.000 | 67.2 | 16.7 |
| 6 | no mirror | 88 | 124 | 208 | 4142 | 75000 | 0 | 0.000 | 67.3 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 88 | 123 | 224 | 66.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
