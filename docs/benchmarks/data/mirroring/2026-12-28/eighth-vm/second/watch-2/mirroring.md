| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 96 | 132 | 185 | 735 | 75000 | 0 | 0.000 | 72.5 | 17.1 |
| 2 | no mirror | 95 | 126 | 189 | 1508 | 75000 | 0 | 0.000 | 70.9 | 16.8 |
| 3 | no mirror | 95 | 134 | 204 | 2071 | 75000 | 0 | 0.000 | 72.0 | 17.6 |
| 4 | no mirror | 95 | 128 | 206 | 650 | 75000 | 0 | 0.000 | 71.3 | 17.1 |
| 5 | no mirror | 95 | 133 | 295 | 2436 | 75000 | 0 | 0.000 | 71.9 | 16.9 |
| 6 | no mirror | 97 | 148 | 218 | 1547 | 75000 | 0 | 0.000 | 73.5 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 95 | 133 | 205 | 71.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
