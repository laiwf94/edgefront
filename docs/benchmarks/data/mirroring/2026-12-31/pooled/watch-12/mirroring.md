| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 115 | 211 | 513 | 2074 | 75000 | 0 | 0.000 | 83.3 | 16.5 |
| 2 | no mirror | 116 | 250 | 602 | 4241 | 75000 | 0 | 0.000 | 79.9 | 17.1 |
| 3 | no mirror | 115 | 302 | 1083 | 4085 | 75000 | 0 | 0.000 | 81.1 | 15.9 |
| 4 | no mirror | 114 | 238 | 668 | 2143 | 75000 | 0 | 0.000 | 84.4 | 17.1 |
| 5 | no mirror | 110 | 223 | 521 | 2381 | 75000 | 0 | 0.000 | 78.0 | 16.9 |
| 6 | no mirror | 109 | 230 | 743 | 4457 | 75000 | 0 | 0.000 | 79.5 | 16.5 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 115 | 234 | 635 | 80.5 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
