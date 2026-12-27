| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 129 | 194 | 428 | 1974 | 75000 | 0 | 0.000 | 93.6 | 17.0 |
| 2 | no mirror | 124 | 188 | 292 | 2126 | 75000 | 0 | 0.000 | 88.8 | 17.3 |
| 3 | no mirror | 129 | 204 | 313 | 1732 | 75000 | 0 | 0.000 | 91.3 | 17.1 |
| 4 | no mirror | 114 | 159 | 1203 | 5364 | 75000 | 0 | 0.000 | 83.5 | 17.1 |
| 5 | no mirror | 128 | 212 | 739 | 5779 | 75000 | 0 | 0.000 | 90.8 | 17.2 |
| 6 | no mirror | 128 | 220 | 355 | 1888 | 75000 | 0 | 0.000 | 93.1 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 128 | 199 | 391 | 91.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
