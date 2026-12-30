| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 170 | 280 | 1547 | 4224 | 75000 | 0 | 0.000 | 126.3 | 17.0 |
| 2 | no mirror | 159 | 224 | 330 | 1720 | 75000 | 0 | 0.000 | 117.7 | 16.3 |
| 3 | no mirror | 162 | 240 | 1319 | 6743 | 75000 | 0 | 0.000 | 122.9 | 16.9 |
| 4 | no mirror | 163 | 242 | 543 | 2759 | 75000 | 0 | 0.000 | 123.2 | 16.8 |
| 5 | no mirror | 162 | 238 | 438 | 4434 | 75000 | 0 | 0.000 | 123.3 | 17.0 |
| 6 | no mirror | 165 | 254 | 1948 | 6081 | 75000 | 0 | 0.000 | 121.2 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 163 | 241 | 931 | 123.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
