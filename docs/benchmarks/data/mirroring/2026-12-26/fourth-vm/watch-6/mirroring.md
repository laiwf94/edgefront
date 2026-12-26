| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 96 | 134 | 335 | 3176 | 75000 | 0 | 0.000 | 66.5 | 17.1 |
| 2 | no mirror | 96 | 141 | 263 | 653 | 75000 | 0 | 0.000 | 68.0 | 17.4 |
| 3 | no mirror | 103 | 141 | 177 | 614 | 75000 | 0 | 0.000 | 70.0 | 17.0 |
| 4 | no mirror | 99 | 153 | 622 | 2948 | 75000 | 0 | 0.000 | 71.9 | 16.9 |
| 5 | no mirror | 100 | 144 | 332 | 2749 | 75000 | 0 | 0.000 | 72.3 | 17.1 |
| 6 | no mirror | 100 | 147 | 260 | 1733 | 75000 | 0 | 0.000 | 71.1 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 100 | 142 | 298 | 70.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
