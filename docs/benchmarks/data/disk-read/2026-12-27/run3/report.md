Kernel 6.18.44-fc-v5796, Intel(R) Xeon(R) Processor @ 2.30GHz, 4 CPUs.
6144 objects of 65536 B, 32 streams, 3s warm-up then 20s measured;
each disk's reads capped at 16 MiB/s, the node's memory at 64 MiB.

| Disks | Hit MiB/s | Requests/s | Hits | Errors | p50 ms | p99 ms |
|---|---|---|---|---|---|---|
| 1 | 18.0 | 288 | 100.00% | 0 | 101.4 | 193.9 |
| 4 | 67.7 | 1083 | 100.00% | 0 | 3.0 | 178.7 |

4 disks serve 3.76 times the hit bytes per second of one.
