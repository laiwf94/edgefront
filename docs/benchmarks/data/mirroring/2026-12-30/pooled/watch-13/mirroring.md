| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 144 | 209 | 281 | 1417 | 75000 | 0 | 0.000 | 111.1 | 17.0 |
| 2 | no mirror | 141 | 207 | 609 | 3985 | 75000 | 0 | 0.000 | 109.7 | 16.8 |
| 3 | no mirror | 149 | 226 | 456 | 2547 | 75000 | 0 | 0.000 | 114.8 | 17.1 |
| 4 | no mirror | 147 | 214 | 470 | 3997 | 75000 | 0 | 0.000 | 113.5 | 16.6 |
| 5 | no mirror | 147 | 224 | 302 | 1222 | 75000 | 0 | 0.000 | 113.3 | 17.6 |
| 6 | no mirror | 149 | 232 | 882 | 3642 | 75000 | 0 | 0.000 | 115.7 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 147 | 219 | 463 | 113.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
