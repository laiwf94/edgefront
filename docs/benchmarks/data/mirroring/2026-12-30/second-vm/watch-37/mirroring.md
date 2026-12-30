| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 122 | 193 | 455 | 1684 | 75000 | 0 | 0.000 | 91.9 | 17.1 |
| 2 | no mirror | 124 | 231 | 918 | 4151 | 75000 | 0 | 0.000 | 93.1 | 16.3 |
| 3 | no mirror | 128 | 238 | 1313 | 3514 | 75000 | 0 | 0.000 | 99.6 | 16.9 |
| 4 | no mirror | 124 | 229 | 782 | 4003 | 75000 | 0 | 0.000 | 97.2 | 17.6 |
| 5 | no mirror | 123 | 198 | 570 | 5200 | 75000 | 0 | 0.000 | 95.3 | 17.1 |
| 6 | no mirror | 126 | 225 | 756 | 3310 | 75000 | 0 | 0.000 | 95.3 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 124 | 227 | 769 | 95.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
