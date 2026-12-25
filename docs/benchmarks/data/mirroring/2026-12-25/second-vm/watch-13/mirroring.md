| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 127 | 221 | 1277 | 8561 | 75000 | 0 | 0.000 | 93.3 | 15.0 |
| 2 | no mirror | 115 | 235 | 2841 | 9174 | 75000 | 0 | 0.000 | 87.6 | 15.3 |
| 3 | no mirror | 128 | 218 | 1778 | 4791 | 75000 | 0 | 0.000 | 95.1 | 15.7 |
| 4 | no mirror | 118 | 211 | 1105 | 3896 | 75000 | 0 | 0.000 | 87.7 | 15.6 |
| 5 | no mirror | 122 | 230 | 1046 | 6213 | 75000 | 0 | 0.000 | 92.5 | 15.8 |
| 6 | no mirror | 137 | 225 | 979 | 5679 | 75000 | 0 | 0.000 | 101.6 | 15.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 124 | 223 | 1191 | 92.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
