| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 128 | 241 | 1573 | 5646 | 75000 | 0 | 0.000 | 96.9 | 16.8 |
| 2 | no mirror | 126 | 230 | 2918 | 10196 | 75000 | 0 | 0.000 | 93.7 | 17.3 |
| 3 | no mirror | 129 | 226 | 1070 | 4737 | 75000 | 0 | 0.000 | 97.5 | 16.9 |
| 4 | no mirror | 130 | 221 | 507 | 9385 | 75000 | 0 | 0.000 | 98.8 | 17.4 |
| 5 | no mirror | 126 | 220 | 1060 | 4949 | 75000 | 0 | 0.000 | 92.7 | 17.4 |
| 6 | no mirror | 126 | 219 | 963 | 3816 | 75000 | 0 | 0.000 | 94.9 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 127 | 223 | 1065 | 95.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
