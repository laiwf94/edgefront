| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 127 | 188 | 428 | 3604 | 75000 | 0 | 0.000 | 95.9 | 17.0 |
| 2 | no mirror | 123 | 181 | 641 | 4183 | 75000 | 0 | 0.000 | 92.8 | 16.8 |
| 3 | no mirror | 123 | 181 | 359 | 5690 | 75000 | 0 | 0.000 | 92.9 | 17.6 |
| 4 | no mirror | 125 | 238 | 1961 | 6438 | 75000 | 0 | 0.000 | 94.5 | 16.8 |
| 5 | no mirror | 121 | 176 | 280 | 1406 | 75000 | 0 | 0.000 | 91.2 | 16.9 |
| 6 | no mirror | 122 | 175 | 397 | 2109 | 75000 | 0 | 0.000 | 92.0 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 181 | 412 | 92.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
