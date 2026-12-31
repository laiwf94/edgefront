| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 112 | 254 | 1065 | 3946 | 75000 | 0 | 0.000 | 81.2 | 16.0 |
| 2 | no mirror | 111 | 278 | 1028 | 3926 | 75000 | 0 | 0.000 | 79.3 | 16.5 |
| 3 | no mirror | 111 | 301 | 777 | 1954 | 75000 | 0 | 0.000 | 79.2 | 17.4 |
| 4 | no mirror | 109 | 182 | 381 | 3753 | 75000 | 0 | 0.000 | 77.5 | 17.6 |
| 5 | no mirror | 115 | 236 | 568 | 1516 | 75000 | 0 | 0.000 | 79.9 | 16.6 |
| 6 | no mirror | 105 | 227 | 561 | 2695 | 75000 | 0 | 0.000 | 76.8 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 111 | 245 | 673 | 79.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
