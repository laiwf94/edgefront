| mode | sets | rounds | baseline p99 (us) | median p99 change | interval | better in | proxy CPU change (us per request) | upper bound within +2% |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| fast shadow, 10% | 5 | 100 | 118 to 230 | -1.0% | -3.3% to +0.6% (96.5%) | 54 of 100 | +1.9 (+1.3 to +2.9) | yes |
| fast shadow, 100% | 5 | 100 | 118 to 230 | +2.6% | +0.1% to +4.7% (96.5%) | 39 of 100 | +13.5 (+12.7 to +14.3) | no |
edgefront-bench: upper bound not within +2%: fast shadow, 100%
