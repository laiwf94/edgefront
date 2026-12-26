| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 105 | 169 | 301 | 1379 | 75000 | 0 | 0.000 | 73.7 | 17.2 |
| 2 | no mirror | 106 | 150 | 253 | 1580 | 75000 | 0 | 0.000 | 73.9 | 16.4 |
| 3 | no mirror | 99 | 135 | 231 | 1252 | 75000 | 0 | 0.000 | 69.1 | 16.9 |
| 4 | no mirror | 106 | 162 | 312 | 1201 | 75000 | 0 | 0.000 | 70.5 | 16.7 |
| 5 | no mirror | 97 | 135 | 226 | 686 | 75000 | 0 | 0.000 | 67.5 | 16.9 |
| 6 | no mirror | 105 | 163 | 255 | 1623 | 75000 | 0 | 0.000 | 76.8 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 105 | 156 | 254 | 72.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
