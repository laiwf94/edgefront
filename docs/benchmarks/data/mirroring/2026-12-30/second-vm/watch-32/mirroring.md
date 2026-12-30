| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 128 | 187 | 423 | 3943 | 75000 | 0 | 0.000 | 96.3 | 17.0 |
| 2 | no mirror | 126 | 199 | 589 | 4220 | 75000 | 0 | 0.000 | 93.7 | 17.4 |
| 3 | no mirror | 125 | 183 | 309 | 1260 | 75000 | 0 | 0.000 | 94.7 | 17.3 |
| 4 | no mirror | 122 | 178 | 623 | 2926 | 75000 | 0 | 0.000 | 89.9 | 17.0 |
| 5 | no mirror | 124 | 178 | 368 | 3049 | 75000 | 0 | 0.000 | 91.7 | 17.1 |
| 6 | no mirror | 122 | 176 | 319 | 1940 | 75000 | 0 | 0.000 | 91.2 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 125 | 181 | 396 | 92.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
