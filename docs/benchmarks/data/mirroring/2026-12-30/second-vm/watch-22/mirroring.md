| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 123 | 193 | 501 | 1913 | 75000 | 0 | 0.000 | 92.7 | 17.1 |
| 2 | no mirror | 126 | 188 | 496 | 2790 | 75000 | 0 | 0.000 | 93.6 | 16.8 |
| 3 | no mirror | 123 | 193 | 611 | 2845 | 75000 | 0 | 0.000 | 92.0 | 17.1 |
| 4 | no mirror | 125 | 188 | 452 | 1924 | 75000 | 0 | 0.000 | 95.9 | 17.4 |
| 5 | no mirror | 126 | 207 | 1182 | 6313 | 75000 | 0 | 0.000 | 97.6 | 17.4 |
| 6 | no mirror | 126 | 197 | 492 | 4138 | 75000 | 0 | 0.000 | 93.2 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 125 | 193 | 498 | 93.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
