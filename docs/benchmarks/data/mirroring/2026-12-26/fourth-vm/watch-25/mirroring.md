| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 108 | 165 | 391 | 1637 | 75000 | 0 | 0.000 | 75.6 | 16.6 |
| 2 | no mirror | 105 | 165 | 422 | 1961 | 75000 | 0 | 0.000 | 72.0 | 16.6 |
| 3 | no mirror | 116 | 187 | 392 | 1841 | 75000 | 0 | 0.000 | 75.1 | 17.0 |
| 4 | no mirror | 110 | 157 | 314 | 1306 | 75000 | 0 | 0.000 | 75.6 | 17.3 |
| 5 | no mirror | 111 | 168 | 978 | 4003 | 75000 | 0 | 0.000 | 78.9 | 16.5 |
| 6 | no mirror | 104 | 152 | 571 | 6972 | 75000 | 0 | 0.000 | 72.0 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 109 | 165 | 407 | 75.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
