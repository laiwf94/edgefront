| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 109 | 176 | 552 | 3923 | 75000 | 0 | 0.000 | 77.6 | 16.7 |
| 2 | no mirror | 104 | 154 | 317 | 2000 | 75000 | 0 | 0.000 | 73.3 | 17.0 |
| 3 | no mirror | 108 | 162 | 278 | 1115 | 75000 | 0 | 0.000 | 78.1 | 16.7 |
| 4 | no mirror | 112 | 167 | 315 | 2224 | 75000 | 0 | 0.000 | 80.9 | 17.3 |
| 5 | no mirror | 109 | 181 | 635 | 4614 | 75000 | 0 | 0.000 | 77.1 | 17.2 |
| 6 | no mirror | 110 | 210 | 391 | 2208 | 75000 | 0 | 0.000 | 75.2 | 16.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 109 | 172 | 354 | 77.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
