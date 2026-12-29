| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 182 | 483 | 2981 | 75000 | 0 | 0.000 | 88.4 | 17.4 |
| 2 | no mirror | 120 | 239 | 918 | 3770 | 75000 | 0 | 0.000 | 89.6 | 17.4 |
| 3 | no mirror | 116 | 174 | 346 | 1181 | 75000 | 0 | 0.000 | 88.3 | 17.0 |
| 4 | no mirror | 115 | 167 | 344 | 4130 | 75000 | 0 | 0.000 | 86.4 | 17.4 |
| 5 | no mirror | 118 | 193 | 544 | 1860 | 75000 | 0 | 0.000 | 89.1 | 16.6 |
| 6 | no mirror | 119 | 187 | 1407 | 4998 | 75000 | 0 | 0.000 | 88.0 | 17.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 117 | 185 | 514 | 88.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
