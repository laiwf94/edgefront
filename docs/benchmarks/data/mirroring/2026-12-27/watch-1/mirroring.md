| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 125 | 197 | 2047 | 4839 | 75000 | 0 | 0.000 | 87.3 | 17.5 |
| 2 | no mirror | 116 | 167 | 1052 | 4626 | 75000 | 0 | 0.000 | 84.7 | 17.3 |
| 3 | no mirror | 142 | 206 | 386 | 4287 | 75000 | 0 | 0.000 | 106.3 | 17.0 |
| 4 | no mirror | 144 | 214 | 305 | 1971 | 75000 | 0 | 0.000 | 106.5 | 17.3 |
| 5 | no mirror | 138 | 209 | 386 | 3886 | 75000 | 0 | 0.000 | 101.3 | 16.7 |
| 6 | no mirror | 121 | 196 | 323 | 5182 | 75000 | 0 | 0.000 | 91.5 | 17.6 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 131 | 202 | 386 | 96.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
