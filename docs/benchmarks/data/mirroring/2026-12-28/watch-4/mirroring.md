| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 100 | 136 | 1702 | 5393 | 75000 | 0 | 0.000 | 75.2 | 17.3 |
| 2 | no mirror | 105 | 458 | 40763 | 67461 | 75000 | 0 | 0.000 | 79.6 | 17.7 |
| 3 | no mirror | 102 | 146 | 1179 | 4746 | 75000 | 0 | 0.000 | 77.9 | 16.7 |
| 4 | no mirror | 101 | 135 | 191 | 625 | 75000 | 0 | 0.000 | 76.4 | 17.1 |
| 5 | no mirror | 101 | 150 | 351 | 4112 | 75000 | 0 | 0.000 | 77.1 | 17.2 |
| 6 | no mirror | 102 | 137 | 254 | 2432 | 75000 | 0 | 0.000 | 77.5 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 102 | 141 | 765 | 77.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
