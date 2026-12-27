# Multi-disk read scaling

Cache week 10 (#105) set this target: with 4 disks, read throughput is at least 3.5 times a single disk's. This page explains how that is measured and gives the numbers.

```sh
cargo build --release --bin edgefront --bin edgefront-bench
sudo bench/disk-read.sh [OUT_DIR]     # default target/bench/disk-read
```

## What runs

`bench/disk-read.sh` runs the same workload on two nodes, one with one disk and one with four. Each disk is a separate block device, and every device is held to the same read bandwidth. The node and its devices are set up so that a hit is a read from a disk:

- **Disks.** Each disk is a loop device over a sparse 1 GiB file on the host (`losetup --direct-io=on`), formatted ext4 and mounted as one `[[cache.disk.devices]]` directory. Every disk has the same `max_bytes`, so the four disks have equal weights. Read-ahead is off (`read_ahead_kb = 0`), so a read costs the device only the bytes it asks for.
- **Bandwidth cap.** The node runs in a cgroup that caps each loop device's reads at 16 MiB/s: `io.max rbps` on cgroup v2 (GitHub's runners), or `blkio.throttle.read_bps_device` on v1. One disk can therefore serve at most 16 MiB/s, and four at most 64 MiB/s.
- **Page cache out of the way.**
  - The same cgroup limits the node's memory, page cache included, to 64 MiB. The objects total 384 MiB, so the kernel cannot keep them, and the page cache is dropped (`drop_caches`) just before the measurement.
  - The node's own memory tier is 1 MiB, enough for 16 objects.
  - The device bytes read during each run come from `/sys/block/loopN/stat`, which shows how much of the hit throughput the devices really served.
- **Fill.**
  - Before it joins the cgroup, the node is filled through `edgefront-bench disk-fill`: 6,144 objects of 64 KiB (`/obj/65536/d1` to `d6144` from `edgefront-bench origin`), asked for once each, in order, on one connection.
  - Even one connection outruns a disk's write queue, so the node skips some writes, as designed (#288). The fill therefore repeats until `GET /disks` counts every object on a disk. On one disk that takes three passes on the VM below and four on a GitHub runner; on four disks, one.
  - The four disks hold 1,444 to 1,591 objects each.
- **Load.**
  - `edgefront-bench disk-read` (`crates/edgefront-bench/src/diskread.rs`) keeps 32 requests on the wire, one per HTTP/1.1 connection. Each stream sends its next request as soon as the last is answered.
  - Each request asks for an object drawn uniformly at random, so every disk gets its share of the reads and no object is hotter than another.
  - After a 3 s warm-up, the requests that complete within the next 20 s are counted. A request counts as a hit when its `Cache-Status` says `hit`. Hit bytes per second is the measure.
  - `edgefront-bench disk-scaling` takes the ratio of the two runs and fails below 3.5.

The bench workflow's `disk-read` job runs the script on every push to main that touches the code, and on pull requests. The job fails if the ratio is below 3.5.

## 27 December 2026: 4-vCPU VM

The host was a 4-vCPU cloud VM: Intel Xeon @ 2.30 GHz, Linux 6.18, cgroup v1, rustc 1.100.1, release build. The script ran three times. Raw results: [data/disk-read/2026-12-27](data/disk-read/2026-12-27).

| Run | 1 disk, hit MiB/s | 4 disks, hit MiB/s | Ratio | 1 disk, requests/s | 4 disks, requests/s |
|---|---:|---:|---:|---:|---:|
| 1 | 18.0 | 68.1 | 3.79 | 288 | 1,090 |
| 2 | 18.0 | 69.3 | 3.85 | 288 | 1,108 |
| 3 | 18.0 | 67.7 | 3.76 | 288 | 1,083 |

Every request in every run was answered 200 from the cache, with no errors.

- **Four disks serve 3.76 to 3.85 times one disk's hit bytes per second**, above the 3.5 target.
- **The disks are the limit.**
  - One disk was read at 16.1 MiB/s, averaged over warm-up and measurement: its cap.
  - Four disks were read at 61.7 to 62.7 MiB/s, close to their 64 MiB/s total. The warm-up's first moments, before every stream has a read queued, pull that average down a little.
- **Why the ratio is below 4.** The hit throughput is a little above what the devices read: 18.0 MiB/s against a 16 MiB/s cap on one disk, and 68.1 against 64 on four. The difference is reads that the 64 MiB the cgroup allows the node kept in page cache. That share is about 11% on one disk and 6% on four, because the four-disk node reads four times as fast and turns its pages over faster. The page cache therefore helps the one-disk run more, which lowers the ratio from 4 to about 3.8.
- **Latency.**
  - On one disk, the 32 streams queue behind a disk that answers about 290 reads a second: a p50 of 101 ms, as Little's law predicts (32 / 288 s).
  - On four disks, the p50 is 3 to 4 ms. The p99 stays at 160 to 180 ms because the throttle releases reads in bursts as its budget refills.
  - This benchmark measures throughput under a bandwidth cap. The latency of an uncapped NVMe drive is the subject of week 22's I/O path work.

## 27 December 2026: GitHub runner, cgroup v2

The bench workflow's `disk-read` job on c3d6082 ran on a 4-vCPU `ubuntu-latest` runner: Intel Xeon 6973P-C, Linux 7.0 (Azure), cgroup v2, so `io.max` and `memory.max` set the limits. [Run](https://github.com/laiwf94/edgefront/actions/runs/52064117432); the results are in its `bench-disk-read` artifact.

| Disks | Hit MiB/s | Requests/s | Hits | Errors | p50 ms | p99 ms | Devices read, MiB/s |
|---|---:|---:|---:|---:|---:|---:|---:|
| 1 | 18.0 | 288 | 100.00% | 0 | 103.9 | 184.7 | 16.1 |
| 4 | 68.9 | 1,102 | 100.00% | 0 | 4.4 | 156.5 | 62.4 |

Four disks served **3.83 times** one disk's hit bytes per second, the same as on the VM. The devices again read at their caps, and the page cache again served a little more of the one-disk run's hits.
