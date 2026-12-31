| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 103 | 227 | 676 | 4037 | 75000 | 0 | 0.000 | 73.5 | 16.6 |
| 2 | no mirror | 105 | 253 | 587 | 1505 | 75000 | 0 | 0.000 | 77.5 | 17.3 |
| 3 | no mirror | 109 | 228 | 508 | 2035 | 75000 | 0 | 0.000 | 79.2 | 17.2 |
| 4 | no mirror | 109 | 242 | 696 | 3144 | 75000 | 0 | 0.000 | 77.7 | 17.1 |
| 5 | no mirror | 116 | 265 | 616 | 1664 | 75000 | 0 | 0.000 | 80.1 | 16.7 |
| 6 | no mirror | 112 | 273 | 969 | 4137 | 75000 | 0 | 0.000 | 76.8 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 109 | 248 | 646 | 77.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
