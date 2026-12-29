| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 200 | 737 | 5084 | 75000 | 0 | 0.000 | 91.6 | 17.2 |
| 2 | no mirror | 119 | 181 | 486 | 3536 | 75000 | 0 | 0.000 | 89.6 | 17.2 |
| 3 | no mirror | 122 | 197 | 458 | 2573 | 75000 | 0 | 0.000 | 94.0 | 17.6 |
| 4 | no mirror | 125 | 212 | 668 | 3046 | 75000 | 0 | 0.000 | 96.4 | 17.6 |
| 5 | no mirror | 120 | 195 | 620 | 2687 | 75000 | 0 | 0.000 | 94.4 | 17.2 |
| 6 | no mirror | 125 | 242 | 1961 | 10164 | 75000 | 0 | 0.000 | 96.4 | 17.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 199 | 644 | 94.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
