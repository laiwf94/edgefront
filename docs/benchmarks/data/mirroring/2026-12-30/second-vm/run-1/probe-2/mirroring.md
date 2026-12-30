| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 123 | 186 | 595 | 4150 | 75000 | 0 | 0.000 | 93.3 | 17.3 |
| 2 | no mirror | 123 | 179 | 373 | 3988 | 75000 | 0 | 0.000 | 94.3 | 17.0 |
| 3 | no mirror | 122 | 186 | 1838 | 4014 | 75000 | 0 | 0.000 | 93.2 | 16.6 |
| 4 | no mirror | 123 | 202 | 1158 | 9120 | 75000 | 0 | 0.000 | 95.1 | 17.0 |
| 5 | no mirror | 118 | 173 | 244 | 1274 | 75000 | 0 | 0.000 | 90.0 | 17.0 |
| 6 | no mirror | 120 | 184 | 805 | 4184 | 75000 | 0 | 0.000 | 90.7 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 185 | 700 | 93.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
