| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 125 | 220 | 2443 | 5852 | 75000 | 0 | 0.000 | 97.6 | 15.8 |
| 2 | no mirror | 128 | 227 | 932 | 4428 | 75000 | 0 | 0.000 | 98.3 | 16.2 |
| 3 | no mirror | 129 | 200 | 616 | 2839 | 75000 | 0 | 0.000 | 96.3 | 15.6 |
| 4 | no mirror | 125 | 180 | 491 | 3566 | 75000 | 0 | 0.000 | 95.5 | 15.6 |
| 5 | no mirror | 125 | 200 | 964 | 4153 | 75000 | 0 | 0.000 | 96.9 | 15.8 |
| 6 | no mirror | 126 | 195 | 598 | 3749 | 75000 | 0 | 0.000 | 97.1 | 15.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 126 | 200 | 774 | 97.0 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
