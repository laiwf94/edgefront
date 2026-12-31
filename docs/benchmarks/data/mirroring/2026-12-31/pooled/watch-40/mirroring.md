| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 104 | 180 | 454 | 1484 | 75000 | 0 | 0.000 | 76.4 | 17.1 |
| 2 | no mirror | 97 | 160 | 370 | 1677 | 75000 | 0 | 0.000 | 72.7 | 17.1 |
| 3 | no mirror | 99 | 199 | 447 | 1398 | 75000 | 0 | 0.000 | 73.6 | 18.1 |
| 4 | no mirror | 113 | 183 | 795 | 4669 | 75000 | 0 | 0.000 | 77.9 | 16.5 |
| 5 | no mirror | 115 | 203 | 626 | 3867 | 75000 | 0 | 0.000 | 85.1 | 17.0 |
| 6 | no mirror | 109 | 254 | 648 | 3849 | 75000 | 0 | 0.000 | 81.6 | 17.2 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 106 | 191 | 540 | 77.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
