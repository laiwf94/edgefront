| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 113 | 266 | 717 | 4192 | 75000 | 0 | 0.000 | 81.2 | 17.0 |
| 2 | no mirror | 104 | 282 | 687 | 3783 | 75000 | 0 | 0.000 | 74.4 | 16.6 |
| 3 | no mirror | 112 | 238 | 599 | 3987 | 75000 | 0 | 0.000 | 80.9 | 17.0 |
| 4 | no mirror | 115 | 260 | 610 | 2087 | 75000 | 0 | 0.000 | 81.6 | 17.1 |
| 5 | no mirror | 108 | 274 | 709 | 2217 | 75000 | 0 | 0.000 | 79.5 | 17.1 |
| 6 | no mirror | 114 | 274 | 582 | 2685 | 75000 | 0 | 0.000 | 80.8 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 113 | 270 | 648 | 80.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
