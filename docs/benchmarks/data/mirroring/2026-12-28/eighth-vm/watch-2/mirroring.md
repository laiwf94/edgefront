| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 94 | 129 | 201 | 3709 | 75000 | 0 | 0.000 | 72.1 | 17.2 |
| 2 | no mirror | 92 | 123 | 230 | 1948 | 75000 | 0 | 0.000 | 68.8 | 17.0 |
| 3 | no mirror | 93 | 130 | 199 | 739 | 75000 | 0 | 0.000 | 71.3 | 17.0 |
| 4 | no mirror | 95 | 128 | 187 | 765 | 75000 | 0 | 0.000 | 71.2 | 17.2 |
| 5 | no mirror | 91 | 120 | 182 | 1742 | 75000 | 0 | 0.000 | 68.1 | 17.2 |
| 6 | no mirror | 97 | 162 | 234 | 666 | 75000 | 0 | 0.000 | 72.5 | 17.4 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 94 | 128 | 200 | 71.3 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
