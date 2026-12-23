`resp`: 2000000 requests a run from 64 connections, 16 pipelined on each, 4 redis-benchmark threads.

| target | command | runs | commands/s | p50 ms | p99 ms | max ms | commands per CPU s | peak RSS MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| edgefront | CL.THROTTLE | 5 | 1331558 | 0.663 | 1.735 | 5.911 | 738007 | 18.9 |
| edgefront | INCR | 5 | 1598721 | 0.543 | 1.079 | 4.999 | 900901 | 20.2 |
| Redis | INCR | 5 | 887705 | 1.055 | 1.591 | 6.311 | 934579 | 19.5 |

| round | target | command | commands/s | p50 ms | p99 ms | max ms |
|---:|---|---|---:|---:|---:|---:|
| 1 | edgefront | CL.THROTTLE | 1331558 | 0.615 | 2.143 | 6.023 |
| 1 | edgefront | INCR | 1597444 | 0.535 | 1.167 | 2.887 |
| 1 | Redis | CL.THROTTLE | not answered | | | |
| 1 | Redis | INCR | 799041 | 1.135 | 1.759 | 4.391 |
| 2 | Redis | CL.THROTTLE | not answered | | | |
| 2 | Redis | INCR | 887705 | 1.087 | 1.551 | 5.951 |
| 2 | edgefront | CL.THROTTLE | 1332445 | 0.639 | 1.615 | 5.559 |
| 2 | edgefront | INCR | 1332445 | 0.623 | 1.183 | 4.607 |
| 3 | edgefront | CL.THROTTLE | 1332445 | 0.663 | 1.383 | 6.191 |
| 3 | edgefront | INCR | 1598721 | 0.543 | 1.079 | 4.999 |
| 3 | Redis | CL.THROTTLE | not answered | | | |
| 3 | Redis | INCR | 887705 | 1.055 | 1.591 | 7.919 |
| 4 | Redis | CL.THROTTLE | not answered | | | |
| 4 | Redis | INCR | 998502 | 0.879 | 1.647 | 6.311 |
| 4 | edgefront | CL.THROTTLE | 1142204 | 0.735 | 2.127 | 5.911 |
| 4 | edgefront | INCR | 1598721 | 0.535 | 1.071 | 5.527 |
| 5 | edgefront | CL.THROTTLE | 1331558 | 0.703 | 1.735 | 5.327 |
| 5 | edgefront | INCR | 1598721 | 0.551 | 1.047 | 6.631 |
| 5 | Redis | CL.THROTTLE | not answered | | | |
| 5 | Redis | INCR | 1141552 | 0.815 | 1.351 | 7.543 |
