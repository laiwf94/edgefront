| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 91 | 144 | 333 | 1788 | 75000 | 0 | 0.000 | 67.9 | 17.2 |
| 2 | no mirror | 90 | 126 | 237 | 3956 | 75000 | 0 | 0.000 | 68.1 | 17.1 |
| 3 | no mirror | 95 | 137 | 794 | 3785 | 75000 | 0 | 0.000 | 71.1 | 17.4 |
| 4 | no mirror | 94 | 161 | 311 | 1450 | 75000 | 0 | 0.000 | 70.5 | 17.6 |
| 5 | no mirror | 94 | 126 | 253 | 5919 | 75000 | 0 | 0.000 | 69.6 | 17.3 |
| 6 | no mirror | 95 | 163 | 275 | 1589 | 75000 | 0 | 0.000 | 71.3 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 94 | 141 | 293 | 70.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
