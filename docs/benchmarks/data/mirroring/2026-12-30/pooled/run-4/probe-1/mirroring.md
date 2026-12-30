| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 157 | 247 | 353 | 1821 | 75000 | 0 | 0.000 | 115.2 | 17.0 |
| 2 | no mirror | 153 | 228 | 355 | 2557 | 75000 | 0 | 0.000 | 117.1 | 16.9 |
| 3 | no mirror | 152 | 228 | 296 | 742 | 75000 | 0 | 0.000 | 117.2 | 16.4 |
| 4 | no mirror | 154 | 230 | 356 | 2183 | 75000 | 0 | 0.000 | 114.4 | 17.0 |
| 5 | no mirror | 150 | 232 | 2216 | 4249 | 75000 | 0 | 0.000 | 116.5 | 17.0 |
| 6 | no mirror | 148 | 216 | 317 | 4231 | 75000 | 0 | 0.000 | 113.7 | 16.7 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 153 | 229 | 354 | 115.9 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
