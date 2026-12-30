| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 117 | 192 | 665 | 4065 | 75000 | 0 | 0.000 | 86.7 | 17.7 |
| 2 | no mirror | 123 | 186 | 348 | 761 | 75000 | 0 | 0.000 | 92.8 | 17.3 |
| 3 | no mirror | 126 | 200 | 849 | 3750 | 75000 | 0 | 0.000 | 91.7 | 16.8 |
| 4 | no mirror | 126 | 221 | 463 | 2435 | 75000 | 0 | 0.000 | 95.7 | 17.2 |
| 5 | no mirror | 119 | 182 | 443 | 1475 | 75000 | 0 | 0.000 | 90.1 | 17.1 |
| 6 | no mirror | 123 | 200 | 826 | 5692 | 75000 | 0 | 0.000 | 90.8 | 17.1 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 123 | 196 | 564 | 91.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
