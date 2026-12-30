| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 173 | 279 | 1244 | 6388 | 75000 | 0 | 0.000 | 129.9 | 16.9 |
| 2 | no mirror | 174 | 297 | 1651 | 6288 | 75000 | 0 | 0.000 | 125.7 | 17.2 |
| 3 | no mirror | 168 | 255 | 454 | 1890 | 75000 | 0 | 0.000 | 125.1 | 16.5 |
| 4 | no mirror | 171 | 252 | 423 | 2595 | 75000 | 0 | 0.000 | 128.1 | 17.1 |
| 5 | no mirror | 172 | 265 | 412 | 2207 | 75000 | 0 | 0.000 | 128.4 | 17.4 |
| 6 | no mirror | 167 | 242 | 365 | 1886 | 75000 | 0 | 0.000 | 126.1 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 172 | 260 | 439 | 127.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
