| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 95 | 132 | 299 | 2502 | 75000 | 0 | 0.000 | 70.4 | 17.6 |
| 2 | no mirror | 98 | 137 | 221 | 669 | 75000 | 0 | 0.000 | 72.4 | 17.4 |
| 3 | no mirror | 97 | 164 | 1764 | 8236 | 75000 | 0 | 0.000 | 71.3 | 17.2 |
| 4 | no mirror | 96 | 146 | 211 | 2165 | 75000 | 0 | 0.000 | 70.8 | 17.6 |
| 5 | no mirror | 94 | 126 | 182 | 1109 | 75000 | 0 | 0.000 | 69.3 | 17.1 |
| 6 | no mirror | 91 | 125 | 316 | 4043 | 75000 | 0 | 0.000 | 66.7 | 17.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 95 | 134 | 260 | 70.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
