| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 181 | 308 | 2786 | 75000 | 0 | 0.000 | 89.3 | 17.2 |
| 2 | no mirror | 116 | 188 | 315 | 5155 | 75000 | 0 | 0.000 | 84.0 | 17.5 |
| 3 | no mirror | 119 | 178 | 282 | 2085 | 75000 | 0 | 0.000 | 87.6 | 16.6 |
| 4 | no mirror | 125 | 194 | 348 | 2218 | 75000 | 0 | 0.000 | 89.9 | 17.2 |
| 5 | no mirror | 126 | 192 | 310 | 1118 | 75000 | 0 | 0.000 | 88.0 | 17.3 |
| 6 | no mirror | 123 | 188 | 444 | 3835 | 75000 | 0 | 0.000 | 86.4 | 16.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 121 | 188 | 312 | 87.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
