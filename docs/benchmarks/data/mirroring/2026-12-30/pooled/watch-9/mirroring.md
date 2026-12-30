| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 172 | 281 | 509 | 2382 | 75000 | 0 | 0.000 | 127.6 | 16.6 |
| 2 | no mirror | 174 | 275 | 1305 | 3816 | 75000 | 0 | 0.000 | 126.9 | 17.3 |
| 3 | no mirror | 173 | 252 | 584 | 4160 | 75000 | 0 | 0.000 | 128.4 | 17.2 |
| 4 | no mirror | 168 | 242 | 361 | 2046 | 75000 | 0 | 0.000 | 128.5 | 16.9 |
| 5 | no mirror | 168 | 244 | 408 | 3622 | 75000 | 0 | 0.000 | 128.1 | 17.4 |
| 6 | no mirror | 172 | 260 | 897 | 2763 | 75000 | 0 | 0.000 | 131.1 | 17.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 172 | 256 | 547 | 128.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
