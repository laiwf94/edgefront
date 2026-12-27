| mode | sets | rounds | baseline p99 (us) | median p99 change | interval | better in | proxy CPU change (us per request) | upper bound within +2% |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| slow shadow, 10% | 5 | 100 | 110 to 233 | +1.0% | -0.6% to +2.4% (96.5%) | 43 of 100 | -0.2 (-0.9 to +0.8) | no |
| slow shadow, 100% | 5 | 100 | 110 to 233 | +0.7% | -1.6% to +2.5% (96.5%) | 47 of 100 | +0.1 (-0.9 to +1.0) | no |
edgefront-bench: upper bound not within +2%: slow shadow, 10%; slow shadow, 100%
