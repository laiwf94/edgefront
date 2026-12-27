| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 131 | 210 | 391 | 4042 | 75000 | 0 | 0.000 | 95.1 | 17.4 |
| 2 | no mirror | 128 | 192 | 686 | 4333 | 75000 | 0 | 0.000 | 92.1 | 16.4 |
| 3 | no mirror | 135 | 204 | 527 | 3678 | 75000 | 0 | 0.000 | 101.1 | 17.0 |
| 4 | no mirror | 125 | 186 | 356 | 1482 | 75000 | 0 | 0.000 | 90.0 | 16.9 |
| 5 | no mirror | 130 | 197 | 398 | 4715 | 75000 | 0 | 0.000 | 93.5 | 16.9 |
| 6 | no mirror | 130 | 197 | 301 | 4216 | 75000 | 0 | 0.000 | 92.4 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 130 | 197 | 394 | 92.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
