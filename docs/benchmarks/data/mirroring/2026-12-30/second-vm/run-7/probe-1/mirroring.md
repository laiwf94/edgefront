| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 119 | 171 | 579 | 4228 | 75000 | 0 | 0.000 | 88.1 | 17.1 |
| 2 | no mirror | 122 | 188 | 485 | 2363 | 75000 | 0 | 0.000 | 91.2 | 17.2 |
| 3 | no mirror | 123 | 190 | 570 | 2365 | 75000 | 0 | 0.000 | 91.1 | 17.2 |
| 4 | no mirror | 123 | 204 | 753 | 3933 | 75000 | 0 | 0.000 | 92.4 | 17.6 |
| 5 | no mirror | 127 | 196 | 676 | 2793 | 75000 | 0 | 0.000 | 93.7 | 17.0 |
| 6 | no mirror | 123 | 196 | 448 | 2473 | 75000 | 0 | 0.000 | 92.8 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 193 | 575 | 91.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
