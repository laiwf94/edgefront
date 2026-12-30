| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 164 | 269 | 2488 | 7261 | 75000 | 0 | 0.000 | 122.5 | 17.4 |
| 2 | no mirror | 169 | 260 | 557 | 4088 | 75000 | 0 | 0.000 | 124.4 | 17.0 |
| 3 | no mirror | 164 | 245 | 571 | 4416 | 75000 | 0 | 0.000 | 124.8 | 17.8 |
| 4 | no mirror | 165 | 242 | 361 | 1496 | 75000 | 0 | 0.000 | 121.9 | 17.0 |
| 5 | no mirror | 174 | 301 | 2523 | 7563 | 75000 | 0 | 0.000 | 131.2 | 16.3 |
| 6 | no mirror | 173 | 274 | 1620 | 6514 | 75000 | 0 | 0.000 | 127.3 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 167 | 264 | 1095 | 124.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
