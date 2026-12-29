| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 121 | 191 | 396 | 2013 | 75000 | 0 | 0.000 | 92.4 | 17.3 |
| 2 | no mirror | 123 | 202 | 512 | 2246 | 75000 | 0 | 0.000 | 95.5 | 17.4 |
| 3 | no mirror | 123 | 185 | 567 | 2969 | 75000 | 0 | 0.000 | 91.5 | 17.4 |
| 4 | no mirror | 121 | 193 | 607 | 4073 | 75000 | 0 | 0.000 | 92.7 | 17.2 |
| 5 | no mirror | 123 | 191 | 564 | 2427 | 75000 | 0 | 0.000 | 91.5 | 16.3 |
| 6 | no mirror | 126 | 214 | 1238 | 4258 | 75000 | 0 | 0.000 | 91.6 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 192 | 566 | 92.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
