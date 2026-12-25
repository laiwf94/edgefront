| mode | sets | rounds | baseline p99 (us) | median p99 change | interval | better in | proxy CPU change (us per request) | upper bound within +2% |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| slow shadow, 10% | 3 | 60 | 118 to 362 | +0.5% | -2.9% to +2.3% (97.3%) | 28 of 60 | +0.7 (-1.1 to +1.9) | no |
| slow shadow, 100% | 3 | 60 | 118 to 362 | +0.1% | -3.1% to +2.6% (97.3%) | 29 of 60 | +0.7 (-0.9 to +2.2) | no |
edgefront-bench: upper bound not within +2%: slow shadow, 10%; slow shadow, 100%
