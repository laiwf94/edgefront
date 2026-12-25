| mode | sets | rounds | baseline p99 (us) | median p99 change | interval | better in | proxy CPU change (us per request) | upper bound within +2% |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| slow shadow, 10% | 1 | 20 | 206 to 362 | -4.1% | -10.5% to +1.8% (95.9%) | 12 of 20 | -0.5 (-3.8 to +5.9) | yes |
| slow shadow, 100% | 1 | 20 | 206 to 362 | -0.8% | -11.8% to +7.0% (95.9%) | 10 of 20 | +1.7 (-4.5 to +3.9) | no |
edgefront-bench: upper bound not within +2%: slow shadow, 100%
