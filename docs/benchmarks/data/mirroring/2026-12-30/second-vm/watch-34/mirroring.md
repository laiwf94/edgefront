| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 142 | 301 | 871 | 3765 | 75000 | 0 | 0.000 | 106.7 | 16.5 |
| 2 | no mirror | 126 | 227 | 2138 | 10675 | 75000 | 0 | 0.000 | 94.9 | 16.6 |
| 3 | no mirror | 126 | 204 | 1818 | 4239 | 75000 | 0 | 0.000 | 94.5 | 17.7 |
| 4 | no mirror | 127 | 217 | 1042 | 4332 | 75000 | 0 | 0.000 | 94.8 | 17.0 |
| 5 | no mirror | 130 | 221 | 863 | 6183 | 75000 | 0 | 0.000 | 95.7 | 16.8 |
| 6 | no mirror | 130 | 219 | 646 | 4277 | 75000 | 0 | 0.000 | 96.3 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 128 | 220 | 956 | 95.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
