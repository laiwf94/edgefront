| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 129 | 198 | 690 | 4072 | 75000 | 0 | 0.000 | 98.5 | 17.4 |
| 2 | no mirror | 127 | 202 | 505 | 2486 | 75000 | 0 | 0.000 | 95.7 | 16.2 |
| 3 | no mirror | 132 | 646 | 5829 | 11377 | 75000 | 0 | 0.000 | 99.1 | 17.2 |
| 4 | no mirror | 129 | 198 | 898 | 4231 | 75000 | 0 | 0.000 | 99.1 | 17.5 |
| 5 | no mirror | 120 | 181 | 1109 | 5755 | 75000 | 0 | 0.000 | 92.1 | 16.8 |
| 6 | no mirror | 123 | 180 | 500 | 2781 | 75000 | 0 | 0.000 | 93.9 | 16.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 128 | 198 | 794 | 97.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
