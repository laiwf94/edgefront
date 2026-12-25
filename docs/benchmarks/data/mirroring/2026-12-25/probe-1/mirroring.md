| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 174 | 1818 | 4817 | 7876 | 75000 | 0 | 0.000 | 131.9 | 17.4 |
| 2 | no mirror | 169 | 1278 | 3092 | 6299 | 75000 | 0 | 0.000 | 128.5 | 17.2 |
| 3 | no mirror | 156 | 1056 | 3181 | 5680 | 75000 | 0 | 0.000 | 123.5 | 17.6 |
| 4 | no mirror | 145 | 934 | 2826 | 7763 | 75000 | 0 | 0.000 | 113.9 | 17.4 |
| 5 | no mirror | 142 | 700 | 1671 | 3592 | 75000 | 0 | 0.000 | 112.9 | 16.4 |
| 6 | no mirror | 152 | 794 | 1950 | 4579 | 75000 | 0 | 0.000 | 119.9 | 16.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 154 | 995 | 2959 | 121.7 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
