| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 172 | 276 | 595 | 4225 | 75000 | 0 | 0.000 | 130.7 | 15.9 |
| 2 | no mirror | 174 | 280 | 597 | 3977 | 75000 | 0 | 0.000 | 131.1 | 16.7 |
| 3 | no mirror | 168 | 257 | 599 | 5427 | 75000 | 0 | 0.000 | 124.0 | 17.4 |
| 4 | no mirror | 170 | 254 | 714 | 6223 | 75000 | 0 | 0.000 | 128.1 | 16.6 |
| 5 | no mirror | 175 | 286 | 821 | 3890 | 75000 | 0 | 0.000 | 130.9 | 16.9 |
| 6 | no mirror | 172 | 270 | 1115 | 4891 | 75000 | 0 | 0.000 | 128.7 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 172 | 273 | 657 | 129.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
