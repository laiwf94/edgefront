| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 161 | 247 | 1102 | 5380 | 75000 | 0 | 0.000 | 119.2 | 17.0 |
| 2 | no mirror | 162 | 238 | 537 | 3802 | 75000 | 0 | 0.000 | 120.1 | 16.5 |
| 3 | no mirror | 159 | 239 | 424 | 1723 | 75000 | 0 | 0.000 | 112.8 | 16.6 |
| 4 | no mirror | 157 | 238 | 2757 | 4330 | 75000 | 0 | 0.000 | 115.5 | 17.1 |
| 5 | no mirror | 153 | 222 | 429 | 3637 | 75000 | 0 | 0.000 | 113.9 | 16.2 |
| 6 | no mirror | 154 | 234 | 1039 | 4258 | 75000 | 0 | 0.000 | 110.1 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 158 | 238 | 788 | 114.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
