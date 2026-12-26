| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 121 | 171 | 292 | 1987 | 75000 | 0 | 0.000 | 92.3 | 15.6 |
| 2 | no mirror | 124 | 176 | 350 | 2456 | 75000 | 0 | 0.000 | 94.7 | 15.6 |
| 3 | no mirror | 123 | 182 | 818 | 3963 | 75000 | 0 | 0.000 | 94.8 | 16.0 |
| 4 | no mirror | 123 | 220 | 3080 | 5981 | 75000 | 0 | 0.000 | 93.6 | 15.5 |
| 5 | no mirror | 126 | 194 | 615 | 2448 | 75000 | 0 | 0.000 | 94.1 | 15.9 |
| 6 | no mirror | 131 | 231 | 947 | 4487 | 75000 | 0 | 0.000 | 102.5 | 15.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 124 | 188 | 717 | 94.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
