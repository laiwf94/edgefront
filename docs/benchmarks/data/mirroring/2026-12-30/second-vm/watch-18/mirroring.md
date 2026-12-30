| round | mode | p50 (us) | p99 (us) | p99.9 (us) | max (us) | completed | failed | copies per request | proxy CPU (us per request) | proxy peak RSS (MiB) |
|---:|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | no mirror | 127 | 194 | 319 | 1334 | 75000 | 0 | 0.000 | 94.4 | 17.0 |
| 2 | no mirror | 126 | 197 | 444 | 1978 | 75000 | 0 | 0.000 | 91.9 | 17.0 |
| 3 | no mirror | 128 | 223 | 573 | 4697 | 75000 | 0 | 0.000 | 96.3 | 17.1 |
| 4 | no mirror | 127 | 273 | 2003 | 8042 | 75000 | 0 | 0.000 | 97.9 | 16.8 |
| 5 | no mirror | 131 | 217 | 494 | 1364 | 75000 | 0 | 0.000 | 100.7 | 17.4 |
| 6 | no mirror | 128 | 230 | 836 | 4006 | 75000 | 0 | 0.000 | 102.1 | 17.3 |

| mode | median p50 (us) | median p99 (us) | median p99.9 (us) | median proxy CPU (us per request) | median copies per request | p99 against the same round's baseline: median (lowest, highest) | confidence interval of that median | median p99 against the baseline's |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| no mirror | 127 | 220 | 534 | 97.1 | 0.000 | +0.00% (+0.00%, +0.00%) | +0.00% to +0.00% (96.9%) | +0.00% |
