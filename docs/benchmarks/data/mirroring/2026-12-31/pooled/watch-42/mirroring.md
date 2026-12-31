| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 104 | 199 | 467 | 1226 | 75000 | 0 | 0.000 | 77.3 | 17.2 |
| 2 | no mirror | 98 | 271 | 1282 | 6674 | 75000 | 0 | 0.000 | 72.0 | 17.1 |
| 3 | no mirror | 104 | 224 | 651 | 1556 | 75000 | 0 | 0.000 | 73.5 | 17.1 |
| 4 | no mirror | 103 | 236 | 607 | 4045 | 75000 | 0 | 0.000 | 75.9 | 17.3 |
| 5 | no mirror | 106 | 260 | 883 | 4170 | 75000 | 0 | 0.000 | 78.1 | 17.5 |
| 6 | no mirror | 109 | 286 | 618 | 1817 | 75000 | 0 | 0.000 | 80.5 | 16.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 104 | 248 | 635 | 76.6 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
