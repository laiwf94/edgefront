| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 121 | 182 | 593 | 3293 | 75000 | 0 | 0.000 | 90.8 | 17.4 |
| 2 | no mirror | 119 | 201 | 758 | 3855 | 75000 | 0 | 0.000 | 90.5 | 17.4 |
| 3 | no mirror | 119 | 182 | 1291 | 4091 | 75000 | 0 | 0.000 | 88.8 | 17.2 |
| 4 | no mirror | 119 | 180 | 571 | 2795 | 75000 | 0 | 0.000 | 89.9 | 17.2 |
| 5 | no mirror | 120 | 230 | 665 | 4053 | 75000 | 0 | 0.000 | 90.7 | 17.3 |
| 6 | no mirror | 120 | 197 | 817 | 4035 | 75000 | 0 | 0.000 | 90.5 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 120 | 190 | 711 | 90.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
