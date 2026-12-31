| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 108 | 191 | 467 | 4149 | 75000 | 0 | 0.000 | 77.3 | 17.2 |
| 2 | no mirror | 104 | 270 | 952 | 5425 | 75000 | 0 | 0.000 | 74.8 | 17.2 |
| 3 | no mirror | 111 | 233 | 592 | 1285 | 75000 | 0 | 0.000 | 78.9 | 17.1 |
| 4 | no mirror | 104 | 213 | 545 | 2383 | 75000 | 0 | 0.000 | 72.3 | 17.1 |
| 5 | no mirror | 106 | 237 | 579 | 1499 | 75000 | 0 | 0.000 | 76.7 | 17.1 |
| 6 | no mirror | 104 | 223 | 514 | 1578 | 75000 | 0 | 0.000 | 74.8 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 105 | 228 | 562 | 75.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
