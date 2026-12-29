| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 118 | 178 | 586 | 1988 | 75000 | 0 | 0.000 | 89.5 | 17.1 |
| 2 | no mirror | 120 | 172 | 443 | 3162 | 75000 | 0 | 0.000 | 88.1 | 17.4 |
| 3 | no mirror | 120 | 243 | 922 | 4009 | 75000 | 0 | 0.000 | 92.1 | 17.3 |
| 4 | no mirror | 117 | 168 | 352 | 1832 | 75000 | 0 | 0.000 | 89.5 | 17.3 |
| 5 | no mirror | 121 | 181 | 760 | 4227 | 75000 | 0 | 0.000 | 92.4 | 17.5 |
| 6 | no mirror | 116 | 169 | 524 | 4185 | 75000 | 0 | 0.000 | 89.3 | 17.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 119 | 175 | 555 | 89.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
