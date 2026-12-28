| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 108 | 179 | 5263 | 16002 | 75000 | 0 | 0.000 | 83.1 | 17.2 |
| 2 | no mirror | 108 | 172 | 331 | 1571 | 75000 | 0 | 0.000 | 80.1 | 17.2 |
| 3 | no mirror | 107 | 162 | 295 | 2567 | 75000 | 0 | 0.000 | 82.8 | 17.4 |
| 4 | no mirror | 116 | 191 | 403 | 2622 | 75000 | 0 | 0.000 | 86.0 | 17.3 |
| 5 | no mirror | 111 | 168 | 313 | 4173 | 75000 | 0 | 0.000 | 84.4 | 17.2 |
| 6 | no mirror | 107 | 166 | 364 | 2739 | 75000 | 0 | 0.000 | 82.0 | 16.8 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 108 | 170 | 347 | 82.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
