| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 100 | 137 | 255 | 2012 | 75000 | 0 | 0.000 | 74.1 | 17.4 |
| 2 | no mirror | 101 | 139 | 245 | 2630 | 75000 | 0 | 0.000 | 75.1 | 17.0 |
| 3 | no mirror | 104 | 158 | 1425 | 5199 | 75000 | 0 | 0.000 | 77.9 | 16.9 |
| 4 | no mirror | 105 | 149 | 288 | 4775 | 75000 | 0 | 0.000 | 79.1 | 17.4 |
| 5 | no mirror | 105 | 193 | 1822 | 4242 | 75000 | 0 | 0.000 | 81.3 | 17.6 |
| 6 | no mirror | 114 | 195 | 1567 | 10197 | 75000 | 0 | 0.000 | 86.9 | 17.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 104 | 153 | 857 | 78.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
