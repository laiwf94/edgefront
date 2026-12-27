| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 80 | 153 | 1193 | 3729 | 75000 | 0 | 0.000 | 61.5 | 17.3 |
| 2 | no mirror | 79 | 108 | 220 | 1460 | 75000 | 0 | 0.000 | 59.6 | 16.6 |
| 3 | no mirror | 80 | 115 | 196 | 2149 | 75000 | 0 | 0.000 | 62.8 | 17.4 |
| 4 | no mirror | 80 | 111 | 140 | 556 | 75000 | 0 | 0.000 | 62.4 | 16.7 |
| 5 | no mirror | 82 | 111 | 165 | 1484 | 75000 | 0 | 0.000 | 62.0 | 17.3 |
| 6 | no mirror | 84 | 110 | 168 | 3999 | 75000 | 0 | 0.000 | 62.3 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 80 | 111 | 182 | 62.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
