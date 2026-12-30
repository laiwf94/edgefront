| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 162 | 253 | 479 | 3954 | 75000 | 0 | 0.000 | 116.7 | 16.5 |
| 2 | no mirror | 160 | 249 | 529 | 2246 | 75000 | 0 | 0.000 | 119.5 | 17.1 |
| 3 | no mirror | 165 | 253 | 511 | 2531 | 75000 | 0 | 0.000 | 122.4 | 17.0 |
| 4 | no mirror | 168 | 272 | 1960 | 4370 | 75000 | 0 | 0.000 | 120.5 | 16.8 |
| 5 | no mirror | 159 | 288 | 2830 | 6039 | 75000 | 0 | 0.000 | 116.9 | 17.7 |
| 6 | no mirror | 159 | 255 | 1093 | 4330 | 75000 | 0 | 0.000 | 113.6 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 161 | 254 | 811 | 118.2 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
