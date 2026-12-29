| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 114 | 163 | 425 | 2181 | 75000 | 0 | 0.000 | 84.8 | 17.1 |
| 2 | no mirror | 112 | 182 | 883 | 4204 | 75000 | 0 | 0.000 | 83.9 | 17.0 |
| 3 | no mirror | 112 | 177 | 950 | 4745 | 75000 | 0 | 0.000 | 86.9 | 17.2 |
| 4 | no mirror | 116 | 170 | 428 | 2162 | 75000 | 0 | 0.000 | 88.5 | 17.2 |
| 5 | no mirror | 113 | 180 | 673 | 4111 | 75000 | 0 | 0.000 | 86.0 | 17.1 |
| 6 | no mirror | 124 | 2449 | 13328 | 25658 | 75000 | 0 | 0.000 | 99.6 | 18.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 114 | 179 | 778 | 86.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
