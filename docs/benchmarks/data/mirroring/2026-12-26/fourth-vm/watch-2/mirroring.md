| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 103 | 140 | 188 | 548 | 75000 | 0 | 0.000 | 70.4 | 17.1 |
| 2 | no mirror | 100 | 155 | 615 | 5662 | 75000 | 0 | 0.000 | 69.3 | 17.1 |
| 3 | no mirror | 101 | 142 | 275 | 2235 | 75000 | 0 | 0.000 | 73.5 | 17.1 |
| 4 | no mirror | 101 | 144 | 242 | 828 | 75000 | 0 | 0.000 | 70.0 | 17.2 |
| 5 | no mirror | 102 | 162 | 488 | 2162 | 75000 | 0 | 0.000 | 74.4 | 17.1 |
| 6 | no mirror | 104 | 151 | 262 | 841 | 75000 | 0 | 0.000 | 71.5 | 16.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 101 | 148 | 268 | 70.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
