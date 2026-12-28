| mode | sets | rounds | baseline p99 (us) | median p99 change | interval | better in | proxy CPU change (us per request) | upper bound within +2% |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| slow shadow, 10% | 8 | 160 | 110 to 233 | +1.0% | -0.3% to +2.6% (95.2%) | 69 of 160 | -0.3 (-0.7 to +0.5) | no |
| slow shadow, 100% | 8 | 160 | 110 to 233 | -0.2% | -1.9% to +1.7% (95.2%) | 80 of 160 | +0.0 (-0.7 to +0.4) | yes |
edgefront-bench: upper bound not within +2%: slow shadow, 10%
