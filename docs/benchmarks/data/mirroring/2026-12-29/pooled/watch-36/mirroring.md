| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 170 | 2011 | 4121 | 75000 | 0 | 0.000 | 88.8 | 17.0 |
| 2 | no mirror | 110 | 160 | 492 | 2723 | 75000 | 0 | 0.000 | 83.7 | 16.6 |
| 3 | no mirror | 112 | 164 | 362 | 2191 | 75000 | 0 | 0.000 | 85.1 | 17.1 |
| 4 | no mirror | 113 | 173 | 484 | 3277 | 75000 | 0 | 0.000 | 85.5 | 17.0 |
| 5 | no mirror | 113 | 162 | 315 | 2131 | 75000 | 0 | 0.000 | 85.5 | 17.1 |
| 6 | no mirror | 111 | 162 | 268 | 770 | 75000 | 0 | 0.000 | 87.9 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 113 | 163 | 423 | 85.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
