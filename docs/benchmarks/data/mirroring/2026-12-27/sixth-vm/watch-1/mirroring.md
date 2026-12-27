| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 83 | 113 | 173 | 656 | 75000 | 0 | 0.000 | 62.4 | 17.4 |
| 2 | no mirror | 80 | 112 | 167 | 760 | 75000 | 0 | 0.000 | 61.5 | 17.5 |
| 3 | no mirror | 83 | 125 | 889 | 3992 | 75000 | 0 | 0.000 | 64.5 | 17.4 |
| 4 | no mirror | 82 | 118 | 160 | 570 | 75000 | 0 | 0.000 | 63.5 | 16.6 |
| 5 | no mirror | 82 | 118 | 220 | 2465 | 75000 | 0 | 0.000 | 61.3 | 17.7 |
| 6 | no mirror | 84 | 173 | 520 | 4064 | 75000 | 0 | 0.000 | 63.7 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 83 | 118 | 197 | 62.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
