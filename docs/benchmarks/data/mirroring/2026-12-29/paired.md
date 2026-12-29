rounds: 8
| case | before (µs) | after (µs) | paired change (min to max) |
|---|---:|---:|---:|
| get | 18.56 | 18.20 | -0.33 (-2.05 to +1.20) |
| get_busy_shadow | 10.79 | 10.78 | -0.09 (-1.23 to +1.77) |
| floor_get | 15.45 | 15.39 | -0.04 (-0.79 to +2.01) |
| floor_get_busy_shadow | 7.72 | 7.44 | -0.23 (-0.93 to +2.09) |
| own (get - floor_get) | 3.56 | 2.30 | -0.75 (-1.67 to +2.00) |
| own (get_busy_shadow - floor_get_busy_shadow) | 3.21 | 2.98 | -0.19 (-2.15 to +2.29) |
