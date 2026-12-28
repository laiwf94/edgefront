| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 190 | 837 | 4055 | 75000 | 0 | 0.000 | 86.9 | 17.5 |
| 2 | no mirror | 121 | 316 | 7594 | 15873 | 75000 | 0 | 0.000 | 91.3 | 17.6 |
| 3 | no mirror | 122 | 208 | 1791 | 6892 | 75000 | 0 | 0.000 | 90.9 | 16.7 |
| 4 | no mirror | 116 | 193 | 450 | 1883 | 75000 | 0 | 0.000 | 87.5 | 17.5 |
| 5 | no mirror | 114 | 184 | 666 | 4072 | 75000 | 0 | 0.000 | 84.0 | 17.4 |
| 6 | no mirror | 113 | 181 | 345 | 1719 | 75000 | 0 | 0.000 | 86.3 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 116 | 192 | 752 | 87.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
