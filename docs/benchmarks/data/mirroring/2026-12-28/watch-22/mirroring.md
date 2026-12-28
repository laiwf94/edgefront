| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 103 | 146 | 235 | 2624 | 75000 | 0 | 0.000 | 77.7 | 17.3 |
| 2 | no mirror | 102 | 141 | 212 | 1486 | 75000 | 0 | 0.000 | 76.7 | 17.7 |
| 3 | no mirror | 105 | 155 | 330 | 3351 | 75000 | 0 | 0.000 | 78.0 | 17.0 |
| 4 | no mirror | 104 | 147 | 224 | 2724 | 75000 | 0 | 0.000 | 80.8 | 16.6 |
| 5 | no mirror | 101 | 147 | 208 | 1576 | 75000 | 0 | 0.000 | 78.1 | 17.3 |
| 6 | no mirror | 104 | 153 | 223 | 1446 | 75000 | 0 | 0.000 | 79.7 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 104 | 147 | 223 | 78.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
