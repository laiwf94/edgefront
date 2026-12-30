| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 123 | 191 | 498 | 2503 | 75000 | 0 | 0.000 | 92.5 | 17.0 |
| 2 | no mirror | 129 | 187 | 491 | 2614 | 75000 | 0 | 0.000 | 96.8 | 16.7 |
| 3 | no mirror | 119 | 176 | 680 | 4012 | 75000 | 0 | 0.000 | 88.1 | 17.3 |
| 4 | no mirror | 126 | 193 | 736 | 3201 | 75000 | 0 | 0.000 | 92.0 | 17.2 |
| 5 | no mirror | 124 | 291 | 1622 | 7061 | 75000 | 0 | 0.000 | 95.6 | 17.6 |
| 6 | no mirror | 126 | 233 | 1587 | 5305 | 75000 | 0 | 0.000 | 94.9 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 125 | 192 | 708 | 93.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
