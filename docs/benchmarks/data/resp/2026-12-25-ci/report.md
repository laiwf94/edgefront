`resp`: 2000000 requests a run from 64 connections, 16 pipelined on each, 4 redis-benchmark threads.

| target | command | runs | commands/s | p50 ms | p99 ms | max ms | commands per CPU s | peak RSS MiB |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| edgefront | CL.THROTTLE | 5 | 1596169 | 0.495 | 3.135 | 7.327 | 913242 | 19.1 |
| edgefront | INCR | 5 | 1996008 | 0.447 | 1.015 | 5.071 | 1098901 | 19.6 |
| Redis + redis-cell | CL.THROTTLE | 5 | 347102 | 2.255 | 22.543 | 35.071 | 359066 | 23.7 |
| Redis + redis-cell | INCR | 5 | 998502 | 0.815 | 1.503 | 4.151 | 1052632 | 25.0 |

| round | target | command | commands/s | p50 ms | p99 ms | max ms |
|---:|---|---|---:|---:|---:|---:|
| 1 | edgefront | CL.THROTTLE | 1331558 | 0.543 | 3.215 | 12.407 |
| 1 | edgefront | INCR | 1331558 | 0.615 | 1.743 | 5.071 |
| 1 | Redis + redis-cell | CL.THROTTLE | 332613 | 2.335 | 25.231 | 35.839 |
| 1 | Redis + redis-cell | INCR | 998004 | 0.863 | 1.503 | 4.263 |
| 2 | Redis + redis-cell | CL.THROTTLE | 347041 | 2.255 | 22.543 | 35.071 |
| 2 | Redis + redis-cell | INCR | 998502 | 0.815 | 2.095 | 6.103 |
| 2 | edgefront | CL.THROTTLE | 1593626 | 0.431 | 3.191 | 5.455 |
| 2 | edgefront | INCR | 1998002 | 0.447 | 0.735 | 4.663 |
| 3 | edgefront | CL.THROTTLE | 1596169 | 0.455 | 3.135 | 7.327 |
| 3 | edgefront | INCR | 1994018 | 0.327 | 3.111 | 6.319 |
| 3 | Redis + redis-cell | CL.THROTTLE | 380156 | 2.207 | 19.727 | 28.223 |
| 3 | Redis + redis-cell | INCR | 998502 | 0.855 | 1.511 | 3.951 |
| 4 | Redis + redis-cell | CL.THROTTLE | 347102 | 2.263 | 23.167 | 36.255 |
| 4 | Redis + redis-cell | INCR | 999001 | 0.791 | 1.391 | 3.887 |
| 4 | edgefront | CL.THROTTLE | 1597444 | 0.519 | 1.431 | 8.759 |
| 4 | edgefront | INCR | 1998002 | 0.439 | 0.799 | 4.231 |
| 5 | edgefront | CL.THROTTLE | 1596169 | 0.495 | 1.167 | 6.207 |
| 5 | edgefront | INCR | 1996008 | 0.471 | 1.015 | 7.239 |
| 5 | Redis + redis-cell | CL.THROTTLE | 362911 | 2.207 | 20.671 | 28.031 |
| 5 | Redis + redis-cell | INCR | 998502 | 0.775 | 1.359 | 4.151 |
