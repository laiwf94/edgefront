| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 131 | 258 | 1038 | 3149 | 75000 | 0 | 0.000 | 101.2 | 16.6 |
| 2 | no mirror | 128 | 262 | 1914 | 5570 | 75000 | 0 | 0.000 | 100.3 | 14.9 |
| 3 | no mirror | 132 | 240 | 2181 | 4326 | 75000 | 0 | 0.000 | 101.9 | 15.9 |
| 4 | no mirror | 126 | 230 | 1325 | 3906 | 75000 | 0 | 0.000 | 96.1 | 15.3 |
| 5 | no mirror | 126 | 186 | 556 | 3686 | 75000 | 0 | 0.000 | 95.1 | 16.3 |
| 6 | no mirror | 127 | 194 | 647 | 4108 | 75000 | 0 | 0.000 | 97.5 | 16.0 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 127 | 235 | 1182 | 98.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
