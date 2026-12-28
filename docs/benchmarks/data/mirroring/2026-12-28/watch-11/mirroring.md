| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 104 | 146 | 323 | 4145 | 75000 | 0 | 0.000 | 77.7 | 17.5 |
| 2 | no mirror | 104 | 159 | 346 | 4080 | 75000 | 0 | 0.000 | 77.9 | 17.3 |
| 3 | no mirror | 108 | 198 | 2173 | 7514 | 75000 | 0 | 0.000 | 83.6 | 17.3 |
| 4 | no mirror | 111 | 181 | 1148 | 4285 | 75000 | 0 | 0.000 | 85.6 | 16.2 |
| 5 | no mirror | 107 | 153 | 293 | 2508 | 75000 | 0 | 0.000 | 78.9 | 17.3 |
| 6 | no mirror | 107 | 155 | 325 | 2884 | 75000 | 0 | 0.000 | 80.4 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 107 | 157 | 335 | 79.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
