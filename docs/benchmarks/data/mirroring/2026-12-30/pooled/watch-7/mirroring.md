| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 170 | 269 | 1305 | 4520 | 75000 | 0 | 0.000 | 127.2 | 17.4 |
| 2 | no mirror | 161 | 231 | 365 | 2501 | 75000 | 0 | 0.000 | 120.8 | 17.2 |
| 3 | no mirror | 160 | 228 | 446 | 3820 | 75000 | 0 | 0.000 | 120.1 | 17.2 |
| 4 | no mirror | 169 | 304 | 854 | 2386 | 75000 | 0 | 0.000 | 129.1 | 17.4 |
| 5 | no mirror | 168 | 248 | 363 | 1944 | 75000 | 0 | 0.000 | 128.3 | 17.2 |
| 6 | no mirror | 163 | 246 | 1340 | 8069 | 75000 | 0 | 0.000 | 120.0 | 16.9 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 166 | 247 | 650 | 124.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
