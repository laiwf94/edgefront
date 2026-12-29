| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 124 | 193 | 434 | 1894 | 75000 | 0 | 0.000 | 94.5 | 16.3 |
| 2 | no mirror | 130 | 230 | 746 | 4099 | 75000 | 0 | 0.000 | 101.3 | 17.8 |
| 3 | no mirror | 129 | 217 | 579 | 2777 | 75000 | 0 | 0.000 | 95.5 | 17.0 |
| 4 | no mirror | 125 | 233 | 684 | 4173 | 75000 | 0 | 0.000 | 96.3 | 17.1 |
| 5 | no mirror | 126 | 219 | 927 | 2942 | 75000 | 0 | 0.000 | 96.5 | 17.5 |
| 6 | no mirror | 128 | 215 | 547 | 2452 | 75000 | 0 | 0.000 | 97.6 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 127 | 218 | 631 | 96.4 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
