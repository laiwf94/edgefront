| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 244 | 665 | 2796 | 75000 | 0 | 0.000 | 86.7 | 17.5 |
| 2 | no mirror | 116 | 238 | 742 | 3975 | 75000 | 0 | 0.000 | 80.9 | 17.3 |
| 3 | no mirror | 112 | 260 | 698 | 2672 | 75000 | 0 | 0.000 | 77.7 | 17.3 |
| 4 | no mirror | 117 | 252 | 618 | 1845 | 75000 | 0 | 0.000 | 82.3 | 16.9 |
| 5 | no mirror | 114 | 269 | 659 | 2766 | 75000 | 0 | 0.000 | 79.7 | 17.3 |
| 6 | no mirror | 106 | 263 | 1161 | 5519 | 75000 | 0 | 0.000 | 75.2 | 16.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 115 | 256 | 682 | 80.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
