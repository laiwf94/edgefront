| mode | sets | rounds | baseline p99 (us) | median p99 change | interval | better in | proxy CPU change (us per request) | upper bound within +2% |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| slow shadow, 10% | 5 | 100 | 118 to 233 | +0.8% | -0.8% to +2.4% (96.5%) | 45 of 100 | -0.3 (-1.2 to +0.9) | no |
| slow shadow, 100% | 5 | 100 | 118 to 233 | +0.1% | -1.9% to +2.0% (96.5%) | 49 of 100 | +0.2 (-0.6 to +1.0) | yes |
edgefront-bench: upper bound not within +2%: slow shadow, 10%
