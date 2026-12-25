| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 123 | 1271 | 4624 | 12305 | 75000 | 0 | 0.000 | 93.5 | 15.5 |
| 2 | no mirror | 131 | 442 | 2503 | 7240 | 75000 | 0 | 0.000 | 99.1 | 15.9 |
| 3 | no mirror | 123 | 651 | 2849 | 5186 | 75000 | 0 | 0.000 | 91.5 | 15.9 |
| 4 | no mirror | 133 | 774 | 3734 | 12358 | 75000 | 0 | 0.000 | 101.7 | 15.7 |
| 5 | no mirror | 123 | 569 | 2468 | 5690 | 75000 | 0 | 0.000 | 96.0 | 15.3 |
| 6 | no mirror | 137 | 286 | 1553 | 3460 | 75000 | 0 | 0.000 | 103.3 | 15.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 127 | 610 | 2676 | 97.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
