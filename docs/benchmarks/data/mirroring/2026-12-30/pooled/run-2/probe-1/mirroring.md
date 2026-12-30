| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 154 | 228 | 337 | 1938 | 75000 | 0 | 0.000 | 113.5 | 17.3 |
| 2 | no mirror | 158 | 234 | 379 | 3895 | 75000 | 0 | 0.000 | 116.3 | 17.2 |
| 3 | no mirror | 159 | 232 | 364 | 1926 | 75000 | 0 | 0.000 | 122.1 | 16.9 |
| 4 | no mirror | 167 | 257 | 506 | 3165 | 75000 | 0 | 0.000 | 128.4 | 16.8 |
| 5 | no mirror | 163 | 238 | 357 | 1419 | 75000 | 0 | 0.000 | 124.9 | 17.5 |
| 6 | no mirror | 161 | 259 | 771 | 3532 | 75000 | 0 | 0.000 | 121.2 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 160 | 236 | 371 | 121.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
