| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 99 | 151 | 282 | 1636 | 75000 | 0 | 0.000 | 71.2 | 17.0 |
| 2 | no mirror | 97 | 138 | 203 | 1078 | 75000 | 0 | 0.000 | 68.8 | 16.9 |
| 3 | no mirror | 97 | 137 | 228 | 1322 | 75000 | 0 | 0.000 | 68.3 | 17.1 |
| 4 | no mirror | 95 | 128 | 220 | 1018 | 75000 | 0 | 0.000 | 66.4 | 17.0 |
| 5 | no mirror | 97 | 132 | 246 | 2396 | 75000 | 0 | 0.000 | 68.8 | 17.3 |
| 6 | no mirror | 99 | 350 | 1847 | 5692 | 75000 | 0 | 0.000 | 71.2 | 17.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 97 | 137 | 237 | 68.8 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
