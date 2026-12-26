| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 97 | 132 | 226 | 710 | 75000 | 0 | 0.000 | 66.1 | 16.2 |
| 2 | no mirror | 99 | 154 | 421 | 1758 | 75000 | 0 | 0.000 | 68.1 | 16.8 |
| 3 | no mirror | 97 | 144 | 573 | 9915 | 75000 | 0 | 0.000 | 68.4 | 17.2 |
| 4 | no mirror | 109 | 175 | 349 | 3098 | 75000 | 0 | 0.000 | 73.5 | 16.9 |
| 5 | no mirror | 104 | 178 | 353 | 4212 | 75000 | 0 | 0.000 | 73.3 | 17.0 |
| 6 | no mirror | 106 | 188 | 420 | 1997 | 75000 | 0 | 0.000 | 74.3 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 101 | 165 | 386 | 70.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
