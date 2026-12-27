| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 83 | 112 | 173 | 571 | 75000 | 0 | 0.000 | 63.2 | 17.3 |
| 2 | no mirror | 93 | 125 | 284 | 4044 | 75000 | 0 | 0.000 | 69.7 | 17.6 |
| 3 | no mirror | 98 | 183 | 387 | 4750 | 75000 | 0 | 0.000 | 74.8 | 17.1 |
| 4 | no mirror | 91 | 123 | 191 | 629 | 75000 | 0 | 0.000 | 70.5 | 16.7 |
| 5 | no mirror | 84 | 111 | 171 | 1362 | 75000 | 0 | 0.000 | 63.7 | 17.3 |
| 6 | no mirror | 92 | 129 | 890 | 4047 | 75000 | 0 | 0.000 | 70.4 | 17.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 91 | 124 | 238 | 70.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
