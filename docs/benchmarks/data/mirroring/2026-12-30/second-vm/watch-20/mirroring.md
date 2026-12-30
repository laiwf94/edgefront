| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 129 | 250 | 991 | 2980 | 75000 | 0 | 0.000 | 99.1 | 17.2 |
| 2 | no mirror | 128 | 207 | 882 | 4276 | 75000 | 0 | 0.000 | 96.5 | 17.2 |
| 3 | no mirror | 129 | 206 | 889 | 4133 | 75000 | 0 | 0.000 | 98.3 | 17.4 |
| 4 | no mirror | 132 | 205 | 671 | 2469 | 75000 | 0 | 0.000 | 99.9 | 17.4 |
| 5 | no mirror | 125 | 199 | 440 | 2129 | 75000 | 0 | 0.000 | 96.3 | 16.9 |
| 6 | no mirror | 130 | 206 | 498 | 4193 | 75000 | 0 | 0.000 | 99.6 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 129 | 206 | 777 | 98.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
