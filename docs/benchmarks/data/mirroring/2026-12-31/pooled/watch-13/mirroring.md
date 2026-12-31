| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 104 | 247 | 561 | 1618 | 75000 | 0 | 0.000 | 74.3 | 15.9 |
| 2 | no mirror | 104 | 207 | 473 | 1199 | 75000 | 0 | 0.000 | 74.4 | 17.2 |
| 3 | no mirror | 109 | 173 | 547 | 4182 | 75000 | 0 | 0.000 | 77.2 | 17.0 |
| 4 | no mirror | 107 | 233 | 548 | 4135 | 75000 | 0 | 0.000 | 75.1 | 17.2 |
| 5 | no mirror | 104 | 204 | 428 | 1687 | 75000 | 0 | 0.000 | 73.7 | 16.8 |
| 6 | no mirror | 107 | 254 | 596 | 2230 | 75000 | 0 | 0.000 | 74.9 | 17.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 105 | 220 | 548 | 74.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
