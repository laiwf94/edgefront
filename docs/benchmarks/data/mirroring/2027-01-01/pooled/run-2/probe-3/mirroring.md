| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 197 | 288 | 4158 | 75000 | 0 | 0.000 | 83.3 | 16.1 |
| 2 | no mirror | 106 | 163 | 226 | 875 | 75000 | 0 | 0.000 | 76.1 | 15.3 |
| 3 | no mirror | 109 | 167 | 247 | 1001 | 75000 | 0 | 0.000 | 79.3 | 15.1 |
| 4 | no mirror | 114 | 180 | 235 | 981 | 75000 | 0 | 0.000 | 83.7 | 15.9 |
| 5 | no mirror | 115 | 171 | 247 | 1641 | 75000 | 0 | 0.000 | 80.8 | 15.6 |
| 6 | no mirror | 108 | 166 | 239 | 880 | 75000 | 0 | 0.000 | 76.5 | 16.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 112 | 169 | 243 | 80.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
