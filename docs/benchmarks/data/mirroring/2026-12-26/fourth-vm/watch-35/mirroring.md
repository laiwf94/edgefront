| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 104 | 185 | 449 | 1831 | 75000 | 0 | 0.000 | 74.5 | 17.4 |
| 2 | no mirror | 100 | 144 | 250 | 2161 | 75000 | 0 | 0.000 | 72.3 | 17.4 |
| 3 | no mirror | 101 | 157 | 301 | 4120 | 75000 | 0 | 0.000 | 69.5 | 17.0 |
| 4 | no mirror | 97 | 132 | 349 | 5672 | 75000 | 0 | 0.000 | 66.8 | 17.2 |
| 5 | no mirror | 98 | 156 | 262 | 2880 | 75000 | 0 | 0.000 | 68.7 | 17.1 |
| 6 | no mirror | 103 | 254 | 1900 | 4217 | 75000 | 0 | 0.000 | 74.4 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 100 | 156 | 325 | 70.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
