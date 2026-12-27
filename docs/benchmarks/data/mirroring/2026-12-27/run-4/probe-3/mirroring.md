| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 167 | 301 | 2700 | 75000 | 0 | 0.000 | 82.0 | 17.4 |
| 2 | no mirror | 122 | 176 | 602 | 3981 | 75000 | 0 | 0.000 | 86.9 | 17.1 |
| 3 | no mirror | 115 | 167 | 292 | 2241 | 75000 | 0 | 0.000 | 83.2 | 17.4 |
| 4 | no mirror | 120 | 177 | 300 | 4094 | 75000 | 0 | 0.000 | 85.6 | 17.3 |
| 5 | no mirror | 123 | 173 | 417 | 5506 | 75000 | 0 | 0.000 | 90.9 | 17.1 |
| 6 | no mirror | 119 | 168 | 270 | 3224 | 75000 | 0 | 0.000 | 89.1 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 171 | 300 | 86.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
