| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 171 | 305 | 1878 | 5122 | 75000 | 0 | 0.000 | 127.3 | 16.5 |
| 2 | no mirror | 167 | 330 | 677 | 1788 | 75000 | 0 | 0.000 | 124.0 | 16.9 |
| 3 | no mirror | 165 | 255 | 1755 | 4244 | 75000 | 0 | 0.000 | 126.0 | 17.0 |
| 4 | no mirror | 166 | 246 | 361 | 740 | 75000 | 0 | 0.000 | 123.9 | 17.3 |
| 5 | no mirror | 166 | 252 | 838 | 3193 | 75000 | 0 | 0.000 | 127.1 | 17.8 |
| 6 | no mirror | 163 | 250 | 953 | 3848 | 75000 | 0 | 0.000 | 124.0 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 166 | 254 | 895 | 125.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
