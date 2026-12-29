| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 114 | 168 | 2464 | 8142 | 75000 | 0 | 0.000 | 86.3 | 17.5 |
| 2 | no mirror | 112 | 157 | 329 | 1010 | 75000 | 0 | 0.000 | 85.7 | 16.4 |
| 3 | no mirror | 110 | 160 | 743 | 4174 | 75000 | 0 | 0.000 | 84.8 | 17.3 |
| 4 | no mirror | 111 | 168 | 642 | 4003 | 75000 | 0 | 0.000 | 86.7 | 17.7 |
| 5 | no mirror | 109 | 177 | 692 | 4235 | 75000 | 0 | 0.000 | 85.2 | 17.2 |
| 6 | no mirror | 112 | 186 | 2644 | 4201 | 75000 | 0 | 0.000 | 84.9 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 112 | 168 | 718 | 85.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
