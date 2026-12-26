| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 202 | 890 | 4724 | 75000 | 0 | 0.000 | 92.8 | 15.7 |
| 2 | no mirror | 123 | 183 | 1753 | 4225 | 75000 | 0 | 0.000 | 95.9 | 15.9 |
| 3 | no mirror | 120 | 223 | 967 | 7987 | 75000 | 0 | 0.000 | 91.1 | 15.9 |
| 4 | no mirror | 125 | 237 | 635 | 2980 | 75000 | 0 | 0.000 | 95.7 | 15.9 |
| 5 | no mirror | 125 | 210 | 439 | 2218 | 75000 | 0 | 0.000 | 99.5 | 15.5 |
| 6 | no mirror | 124 | 201 | 459 | 4640 | 75000 | 0 | 0.000 | 96.4 | 16.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 206 | 763 | 95.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
