| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 116 | 248 | 597 | 1481 | 75000 | 0 | 0.000 | 80.8 | 17.0 |
| 2 | no mirror | 114 | 221 | 929 | 4656 | 75000 | 0 | 0.000 | 83.5 | 17.2 |
| 3 | no mirror | 116 | 258 | 700 | 4037 | 75000 | 0 | 0.000 | 83.5 | 16.5 |
| 4 | no mirror | 115 | 223 | 518 | 2210 | 75000 | 0 | 0.000 | 80.4 | 17.3 |
| 5 | no mirror | 123 | 286 | 674 | 1741 | 75000 | 0 | 0.000 | 87.3 | 17.2 |
| 6 | no mirror | 114 | 283 | 735 | 2643 | 75000 | 0 | 0.000 | 80.0 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 115 | 253 | 687 | 82.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
