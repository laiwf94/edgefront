| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 153 | 268 | 559 | 3087 | 75000 | 0 | 0.000 | 117.1 | 16.7 |
| 2 | no mirror | 149 | 232 | 345 | 1733 | 75000 | 0 | 0.000 | 113.3 | 17.4 |
| 3 | no mirror | 151 | 230 | 815 | 3429 | 75000 | 0 | 0.000 | 112.5 | 15.9 |
| 4 | no mirror | 151 | 234 | 1683 | 3971 | 75000 | 0 | 0.000 | 114.3 | 17.3 |
| 5 | no mirror | 152 | 232 | 354 | 2038 | 75000 | 0 | 0.000 | 116.8 | 17.0 |
| 6 | no mirror | 147 | 217 | 313 | 1710 | 75000 | 0 | 0.000 | 113.6 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 151 | 232 | 457 | 113.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
