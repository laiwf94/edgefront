| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 120 | 197 | 515 | 2677 | 75000 | 0 | 0.000 | 84.9 | 17.2 |
| 2 | no mirror | 118 | 202 | 547 | 4065 | 75000 | 0 | 0.000 | 84.5 | 17.2 |
| 3 | no mirror | 128 | 205 | 463 | 2237 | 75000 | 0 | 0.000 | 93.2 | 17.2 |
| 4 | no mirror | 117 | 216 | 713 | 2703 | 75000 | 0 | 0.000 | 87.1 | 17.4 |
| 5 | no mirror | 116 | 285 | 1053 | 4238 | 75000 | 0 | 0.000 | 85.2 | 17.2 |
| 6 | no mirror | 115 | 198 | 499 | 1974 | 75000 | 0 | 0.000 | 82.8 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 118 | 204 | 531 | 85.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
