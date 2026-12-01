# Eviction policies and disk admission on public CDN traces

Cache week 8 (#99): the memory tier's current eviction, S3-FIFO (the three-queue FIFO in `store/evict/s3fifo.rs`), against LRU, SIEVE and W-TinyLFU on three public CDN traces at five cache sizes, and what the disk tier's second-hit admission filter saves in writes. Measured with `cache_sim` (`crates/edgefront-cache/src/bin/cache_sim.rs`) on a 4-vCPU cloud VM (Intel Xeon @ 2.10 GHz, 15 GiB, Linux 6.18, rustc 1.97.0, release build) on 1 December 2026, on top of commit 1d8404e with this change. The raw results, one JSON report per run, are in [data/eviction](data/eviction).

## Traces

All three are libCacheSim's oracleGeneral files from its public collection of cache traces (the libCacheSim README lists where to download them): `2019_wiki/wiki_2019t`, Wikimedia's text CDN in 2019, and `2022_metaCDN/meta_rnha` and `meta_reag`, two clusters of Meta's CDN in 2022. Each is read as published, zstd-compressed, one record at a time.

| Trace | Requests replayed | Objects | Footprint | Median request (first 2 M) |
|---|---:|---:|---:|---:|
| wiki_2019t | 207,646,002 | 18,394,481 | 400 GiB | 22.9 KB |
| meta_rnha | 95,841,463 | 35,009,027 | 18.2 TiB | 56 KB |
| meta_reag | 45,425,251 | 12,244,114 | 9.0 TiB | 21 KB |

The Meta traces write 4294967295 (2^32 - 1) as the size of a request whose size is unknown: 839,205 of meta_rnha's 96,680,668 records (0.9%) and 198,055 of meta_reag's 45,623,306 (0.4%). Read as sizes, they are three quarters of all bytes, and since many of their objects are also asked for at a real size, a copy stored at, say, 155 KB was credited with a 4 GiB hit; the byte hit ratios came out meaningless. `cache_sim --max-size 4294967294` skips those requests before any simulation or the footprint sees them, and every Meta number here is with it. What is left still has a heavy tail: in the first 20 M requests of each, requests for objects over 8 MiB are about 9% of the requests and 95 to 97% of the bytes, so on Meta the byte hit ratio is mostly the large objects' and the request hit ratio is the small ones'. An object asked for at more than one size (0.1 to 0.3% of objects in the first 10 M requests, under 0.2% of their bytes once placeholders are gone) is stored at the size of the request that stored it, and a hit counts the request's own size.

## How it runs

```sh
cache_sim -s 0.1%,0.3%,1%,3%,10% --admission all,second-hit --output json wiki_2019t.oracleGeneral.zst
cache_sim -s 0.1%,0.3%,1%,3%,10% --admission all,second-hit --max-size 4294967294 --output json meta_rnha.oracleGeneral.zst
cache_sim -s 0.1%,0.3%,1%,3%,10% --admission all,second-hit --max-size 4294967294 --output json meta_reag.oracleGeneral.zst
```

Sizes are shares of each trace's footprint (the bytes of its distinct objects), so the five sizes mean the same thing on every trace. Each run is one pass over the trace feeding 40 simulations (4 policies, 5 sizes, 2 admissions) on 4 threads, after a first pass that measures the footprint. A request is a lookup; a miss is stored, as the cache does after a fetch, and is a write. A simulated policy is the eviction algorithm alone over ids and sizes: `s3fifo` is a model of one memory shard that a property test holds to a one-shard `MemoryStore` on every request, `lru` is the baseline, and `sieve` and `wtinylfu` are the stores' own code (docs/DESIGN.md, "Simulating eviction on traces"). It leaves out the 16-way sharding, slicing (an object over 8 MiB is one object here, where the store keeps 1 MiB slices), revalidation and purges.

## Speed: 100 million requests in under 2 minutes

The first 100,000,000 requests of wiki_2019t through all four policies at 400 MiB, 1.2, 4, 12 and 40 GiB, 20 simulations in one pass:

```sh
cache_sim --limit 100000000 -s 400MiB,1200MiB,4GiB,12GiB,40GiB wiki_2019t.oracleGeneral.zst
```

| Run | Wall time | Rate (all 20 together) | Peak RSS |
|---|---:|---:|---:|
| 1 | 118.9 s | 0.84 M requests/s | not measured |
| 2 | 114.9 s | 0.87 M requests/s | 917 MiB |

That is well inside the week's 5 minutes, and each line of the table has hit ratio and byte hit ratio per policy and size ([data/eviction/wiki_2019t_100m_timing.json](data/eviction/wiki_2019t_100m_timing.json)). The full runs above, 40 simulations each plus the footprint pass, took 4.6 minutes for meta_rnha and 10 to 13 minutes for all 207.6 M requests of wiki_2019t, of which the single-threaded footprint pass is about 1.5 minutes.

## Eviction

Write-through (`--admission all`); the best ratio at each size is in bold. Writes and bytes written are what a write-through disk tier behind that memory would take.

### wiki_2019t

| Size | Cache | Policy | Hit ratio | Byte hit ratio | Writes | Written |
|---|---:|---|---:|---:|---:|---:|
| 0.1% | 410 MiB | S3-FIFO (current) | **0.2369** | **0.3096** | 158.45 M | 4.4 TiB |
| 0.1% | 410 MiB | LRU | 0.1769 | 0.2143 | 170.91 M | 5.0 TiB |
| 0.1% | 410 MiB | SIEVE | 0.2321 | 0.3072 | 159.44 M | 4.4 TiB |
| 0.1% | 410 MiB | W-TinyLFU | 0.2335 | 0.3065 | 159.16 M | 4.4 TiB |
| 0.3% | 1.2 GiB | S3-FIFO (current) | **0.3522** | **0.4506** | 134.51 M | 3.5 TiB |
| 0.3% | 1.2 GiB | LRU | 0.2804 | 0.3477 | 149.42 M | 4.1 TiB |
| 0.3% | 1.2 GiB | SIEVE | 0.3442 | 0.4459 | 136.18 M | 3.5 TiB |
| 0.3% | 1.2 GiB | W-TinyLFU | 0.3466 | 0.4471 | 135.67 M | 3.5 TiB |
| 1% | 4.0 GiB | S3-FIFO (current) | **0.5128** | **0.6229** | 101.17 M | 2.4 TiB |
| 1% | 4.0 GiB | LRU | 0.4388 | 0.5341 | 116.53 M | 2.9 TiB |
| 1% | 4.0 GiB | SIEVE | 0.5067 | 0.6191 | 102.44 M | 2.4 TiB |
| 1% | 4.0 GiB | W-TinyLFU | 0.5069 | 0.6197 | 102.38 M | 2.4 TiB |
| 3% | 12.0 GiB | S3-FIFO (current) | **0.6691** | 0.7624 | 68.72 M | 1.5 TiB |
| 3% | 12.0 GiB | LRU | 0.6066 | 0.7025 | 81.69 M | 1.9 TiB |
| 3% | 12.0 GiB | SIEVE | 0.6689 | **0.7624** | 68.76 M | 1.5 TiB |
| 3% | 12.0 GiB | W-TinyLFU | 0.6667 | 0.7613 | 69.20 M | 1.5 TiB |
| 10% | 40.0 GiB | S3-FIFO (current) | **0.8120** | **0.8699** | 39.03 M | 840 GiB |
| 10% | 40.0 GiB | LRU | 0.7695 | 0.8382 | 47.86 M | 1.0 TiB |
| 10% | 40.0 GiB | SIEVE | 0.8104 | 0.8679 | 39.36 M | 853 GiB |
| 10% | 40.0 GiB | W-TinyLFU | 0.8114 | 0.8696 | 39.16 M | 841 GiB |

S3-FIFO has the best hit ratio at every size, 4.3 to 7.4 points over LRU, and writes 7 to 18% less than LRU. SIEVE and W-TinyLFU stay within 0.8 points of it.

### meta_rnha

| Size | Cache | Policy | Hit ratio | Byte hit ratio | Writes | Written |
|---|---:|---|---:|---:|---:|---:|
| 0.1% | 18.6 GiB | S3-FIFO (current) | 0.2990 | 0.9357 | 67.18 M | 51.8 TiB |
| 0.1% | 18.6 GiB | LRU | **0.3148** | **0.9360** | 65.67 M | 51.6 TiB |
| 0.1% | 18.6 GiB | SIEVE | 0.3061 | 0.9359 | 66.50 M | 51.7 TiB |
| 0.1% | 18.6 GiB | W-TinyLFU | 0.2876 | 0.9117 | 68.24 M | 52.3 TiB |
| 0.3% | 55.8 GiB | S3-FIFO (current) | 0.3271 | **0.9450** | 64.49 M | 44.3 TiB |
| 0.3% | 55.8 GiB | LRU | **0.3424** | 0.9435 | 63.02 M | 45.6 TiB |
| 0.3% | 55.8 GiB | SIEVE | 0.3343 | 0.9441 | 63.80 M | 45.0 TiB |
| 0.3% | 55.8 GiB | W-TinyLFU | 0.3214 | 0.9321 | 65.03 M | 45.6 TiB |
| 1% | 186 GiB | S3-FIFO (current) | 0.3648 | **0.9544** | 60.88 M | 36.8 TiB |
| 1% | 186 GiB | LRU | **0.3840** | 0.9524 | 59.03 M | 38.4 TiB |
| 1% | 186 GiB | SIEVE | 0.3734 | 0.9535 | 60.05 M | 37.5 TiB |
| 1% | 186 GiB | W-TinyLFU | 0.3640 | 0.9527 | 60.96 M | 37.9 TiB |
| 3% | 558 GiB | S3-FIFO (current) | 0.4102 | **0.9622** | 56.53 M | 30.5 TiB |
| 3% | 558 GiB | LRU | **0.4318** | 0.9605 | 54.46 M | 31.8 TiB |
| 3% | 558 GiB | SIEVE | 0.4188 | 0.9616 | 55.70 M | 31.0 TiB |
| 3% | 558 GiB | W-TinyLFU | 0.4154 | 0.9616 | 56.03 M | 31.0 TiB |
| 10% | 1.8 TiB | S3-FIFO (current) | 0.4793 | **0.9697** | 49.90 M | 24.5 TiB |
| 10% | 1.8 TiB | LRU | **0.4974** | 0.9686 | 48.17 M | 25.3 TiB |
| 10% | 1.8 TiB | SIEVE | 0.4852 | 0.9691 | 49.34 M | 24.9 TiB |
| 10% | 1.8 TiB | W-TinyLFU | 0.4922 | 0.9692 | 48.66 M | 24.9 TiB |

### meta_reag

| Size | Cache | Policy | Hit ratio | Byte hit ratio | Writes | Written |
|---|---:|---|---:|---:|---:|---:|
| 0.1% | 9.2 GiB | S3-FIFO (current) | 0.5474 | 0.9514 | 20.56 M | 18.0 TiB |
| 0.1% | 9.2 GiB | LRU | **0.5569** | 0.9521 | 20.13 M | 17.8 TiB |
| 0.1% | 9.2 GiB | SIEVE | 0.5519 | **0.9524** | 20.35 M | 17.7 TiB |
| 0.1% | 9.2 GiB | W-TinyLFU | 0.5448 | 0.9285 | 20.65 M | 17.5 TiB |
| 0.3% | 27.6 GiB | S3-FIFO (current) | 0.5740 | **0.9593** | 19.35 M | 15.1 TiB |
| 0.3% | 27.6 GiB | LRU | **0.5842** | 0.9583 | 18.89 M | 15.4 TiB |
| 0.3% | 27.6 GiB | SIEVE | 0.5793 | 0.9591 | 19.11 M | 15.2 TiB |
| 0.3% | 27.6 GiB | W-TinyLFU | 0.5721 | 0.9441 | 19.43 M | 15.4 TiB |
| 1% | 92.2 GiB | S3-FIFO (current) | 0.6018 | **0.9648** | 18.09 M | 13.0 TiB |
| 1% | 92.2 GiB | LRU | **0.6136** | 0.9642 | 17.55 M | 13.3 TiB |
| 1% | 92.2 GiB | SIEVE | 0.6079 | 0.9647 | 17.81 M | 13.1 TiB |
| 1% | 92.2 GiB | W-TinyLFU | 0.5998 | 0.9575 | 18.18 M | 13.5 TiB |
| 3% | 276 GiB | S3-FIFO (current) | 0.6300 | **0.9689** | 16.81 M | 11.5 TiB |
| 3% | 276 GiB | LRU | **0.6413** | 0.9682 | 16.29 M | 11.8 TiB |
| 3% | 276 GiB | SIEVE | 0.6347 | 0.9686 | 16.59 M | 11.6 TiB |
| 3% | 276 GiB | W-TinyLFU | 0.6295 | 0.9678 | 16.83 M | 11.9 TiB |
| 10% | 922 GiB | S3-FIFO (current) | 0.6655 | **0.9726** | 15.20 M | 10.1 TiB |
| 10% | 922 GiB | LRU | **0.6735** | 0.9719 | 14.83 M | 10.4 TiB |
| 10% | 922 GiB | SIEVE | 0.6686 | 0.9723 | 15.05 M | 10.3 TiB |
| 10% | 922 GiB | W-TinyLFU | 0.6665 | 0.9716 | 15.15 M | 10.5 TiB |

On both Meta clusters LRU has the best request hit ratio at every size, 0.8 to 2.2 points over S3-FIFO, with SIEVE between them. On bytes, S3-FIFO, LRU and SIEVE are within 0.3 points of each other at every size, S3-FIFO the highest from 0.3% up. W-TinyLFU falls behind on bytes at the small sizes (2.4 points at 0.1%, under 0.1 at 3%): its window is 1% of the cache (190 MiB at 0.1% of meta_rnha), an object larger than the window is a candidate as soon as it arrives and loses its duel against anything read more often, and on these traces large objects are nearly all the bytes.

### What this means for the default

S3-FIFO stays the default. It is clearly ahead on the Wikimedia trace, at most 2.2 points of request hit ratio behind LRU on Meta's, and level on bytes there; it also has the cheapest hit of the three store policies (47 ns against SIEVE's 73 and W-TinyLFU's 156 in `benches/eviction.rs`). SIEVE is a close second everywhere. A store whose traffic looks like Meta's clusters can pick `eviction = "sieve"` and switch at run time to compare; LRU is not offered, as it falls 4 to 7 points behind on Wikimedia's.

## Disk admission

`--admission second-hit` puts the disk tier's filter in front of each policy: a miss is stored only on the object's second request within a window of 1,000,000 first sightings (the default `admission_window`). An object over 8 MiB skips the filter and is stored on its first request (`--admission-bypass`, by default the cache's `max_object_bytes`), as the store writes a large response's slices at once. Here the simulated cache stands for the disk tier alone and a first sighting is stored nowhere, where the real store keeps it in memory and writes it on a memory hit, so the byte hit ratio lost here is an upper bound on the real tier's.

### wiki_2019t

| Size | Policy | Byte hit ratio, all | second-hit | change | Writes, all | second-hit | fewer writes | fewer bytes written |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 0.1% | S3-FIFO (current) | 0.3096 | 0.3103 | +0.07 | 158.45 M | 100.37 M | 36.7% | 30.2% |
| 0.1% | LRU | 0.2143 | 0.2348 | +2.05 | 170.91 M | 110.27 M | 35.5% | 29.1% |
| 0.1% | SIEVE | 0.3072 | 0.3103 | +0.32 | 159.44 M | 101.10 M | 36.6% | 30.3% |
| 0.1% | W-TinyLFU | 0.3065 | 0.3091 | +0.26 | 159.16 M | 100.78 M | 36.7% | 30.3% |
| 0.3% | S3-FIFO (current) | 0.4506 | 0.4515 | +0.09 | 134.51 M | 76.78 M | 42.9% | 37.6% |
| 0.3% | LRU | 0.3477 | 0.3801 | +3.24 | 149.42 M | 86.93 M | 41.8% | 36.8% |
| 0.3% | SIEVE | 0.4459 | 0.4499 | +0.40 | 136.18 M | 78.19 M | 42.6% | 37.6% |
| 0.3% | W-TinyLFU | 0.4471 | 0.4505 | +0.34 | 135.67 M | 77.39 M | 43.0% | 37.9% |
| 1% | S3-FIFO (current) | 0.6229 | 0.6217 | -0.12 | 101.17 M | 45.55 M | 55.0% | 52.1% |
| 1% | LRU | 0.5341 | 0.5762 | +4.21 | 116.53 M | 51.78 M | 55.6% | 53.2% |
| 1% | SIEVE | 0.6191 | 0.6232 | +0.41 | 102.44 M | 47.00 M | 54.1% | 51.4% |
| 1% | W-TinyLFU | 0.6197 | 0.6228 | +0.30 | 102.38 M | 45.94 M | 55.1% | 52.6% |
| 3% | S3-FIFO (current) | 0.7624 | 0.7613 | -0.10 | 68.72 M | 20.62 M | 70.0% | 69.4% |
| 3% | LRU | 0.7025 | 0.7391 | +3.65 | 81.69 M | 21.86 M | 73.2% | 73.3% |
| 3% | SIEVE | 0.7624 | 0.7646 | +0.22 | 68.76 M | 21.82 M | 68.3% | 67.6% |
| 3% | W-TinyLFU | 0.7613 | 0.7629 | +0.16 | 69.20 M | 21.34 M | 69.2% | 68.6% |
| 10% | S3-FIFO (current) | 0.8699 | 0.8653 | -0.46 | 39.03 M | 7.68 M | 80.3% | 80.6% |
| 10% | LRU | 0.8382 | 0.8603 | +2.21 | 47.86 M | 8.19 M | 82.9% | 83.3% |
| 10% | SIEVE | 0.8679 | 0.8644 | -0.35 | 39.36 M | 8.18 M | 79.2% | 79.4% |
| 10% | W-TinyLFU | 0.8696 | 0.8649 | -0.47 | 39.16 M | 8.35 M | 78.7% | 78.7% |

### meta_rnha

| Size | Policy | Byte hit ratio, all | second-hit | change | Writes, all | second-hit | fewer writes | fewer bytes written |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 0.1% | S3-FIFO (current) | 0.9357 | 0.9322 | -0.35 | 67.18 M | 20.43 M | 69.6% | 12.8% |
| 0.1% | LRU | 0.9360 | 0.9323 | -0.37 | 65.67 M | 19.71 M | 70.0% | 12.5% |
| 0.1% | SIEVE | 0.9359 | 0.9322 | -0.37 | 66.50 M | 20.13 M | 69.7% | 12.5% |
| 0.1% | W-TinyLFU | 0.9117 | 0.9021 | -0.96 | 68.24 M | 21.07 M | 69.1% | 12.2% |
| 0.3% | S3-FIFO (current) | 0.9450 | 0.9411 | -0.40 | 64.49 M | 18.36 M | 71.5% | 14.2% |
| 0.3% | LRU | 0.9435 | 0.9395 | -0.39 | 63.02 M | 17.78 M | 71.8% | 13.9% |
| 0.3% | SIEVE | 0.9441 | 0.9401 | -0.40 | 63.80 M | 18.13 M | 71.6% | 13.8% |
| 0.3% | W-TinyLFU | 0.9321 | 0.9266 | -0.55 | 65.03 M | 18.61 M | 71.4% | 13.5% |
| 1% | S3-FIFO (current) | 0.9544 | 0.9502 | -0.42 | 60.88 M | 15.71 M | 74.2% | 16.4% |
| 1% | LRU | 0.9524 | 0.9485 | -0.39 | 59.03 M | 15.04 M | 74.5% | 16.5% |
| 1% | SIEVE | 0.9535 | 0.9493 | -0.42 | 60.05 M | 15.49 M | 74.2% | 16.1% |
| 1% | W-TinyLFU | 0.9527 | 0.9487 | -0.40 | 60.96 M | 15.89 M | 73.9% | 15.8% |
| 3% | S3-FIFO (current) | 0.9622 | 0.9580 | -0.41 | 56.53 M | 13.32 M | 76.4% | 18.5% |
| 3% | LRU | 0.9605 | 0.9565 | -0.40 | 54.46 M | 12.71 M | 76.7% | 18.8% |
| 3% | SIEVE | 0.9616 | 0.9572 | -0.43 | 55.70 M | 13.07 M | 76.5% | 18.2% |
| 3% | W-TinyLFU | 0.9616 | 0.9574 | -0.42 | 56.03 M | 13.49 M | 75.9% | 17.5% |
| 10% | S3-FIFO (current) | 0.9697 | 0.9658 | -0.38 | 49.90 M | 11.18 M | 77.6% | 20.4% |
| 10% | LRU | 0.9686 | 0.9645 | -0.41 | 48.17 M | 11.04 M | 77.1% | 19.6% |
| 10% | SIEVE | 0.9691 | 0.9650 | -0.41 | 49.34 M | 11.13 M | 77.5% | 19.8% |
| 10% | W-TinyLFU | 0.9692 | 0.9650 | -0.42 | 48.66 M | 11.51 M | 76.4% | 18.7% |

### meta_reag

| Size | Policy | Byte hit ratio, all | second-hit | change | Writes, all | second-hit | fewer writes | fewer bytes written |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| 0.1% | S3-FIFO (current) | 0.9514 | 0.9498 | -0.16 | 20.56 M | 8.24 M | 59.9% | 14.8% |
| 0.1% | LRU | 0.9521 | 0.9506 | -0.15 | 20.13 M | 7.99 M | 60.3% | 15.3% |
| 0.1% | SIEVE | 0.9524 | 0.9508 | -0.16 | 20.35 M | 8.13 M | 60.1% | 15.2% |
| 0.1% | W-TinyLFU | 0.9285 | 0.9274 | -0.11 | 20.65 M | 8.25 M | 60.0% | 15.4% |
| 0.3% | S3-FIFO (current) | 0.9593 | 0.9574 | -0.19 | 19.35 M | 7.21 M | 62.7% | 17.1% |
| 0.3% | LRU | 0.9583 | 0.9568 | -0.16 | 18.89 M | 7.00 M | 63.0% | 17.4% |
| 0.3% | SIEVE | 0.9591 | 0.9572 | -0.18 | 19.11 M | 7.11 M | 62.8% | 17.0% |
| 0.3% | W-TinyLFU | 0.9441 | 0.9399 | -0.42 | 19.43 M | 7.24 M | 62.7% | 17.0% |
| 1% | S3-FIFO (current) | 0.9648 | 0.9627 | -0.21 | 18.09 M | 6.24 M | 65.5% | 19.1% |
| 1% | LRU | 0.9642 | 0.9623 | -0.19 | 17.55 M | 5.98 M | 65.9% | 19.4% |
| 1% | SIEVE | 0.9647 | 0.9626 | -0.21 | 17.81 M | 6.13 M | 65.6% | 19.0% |
| 1% | W-TinyLFU | 0.9575 | 0.9536 | -0.40 | 18.18 M | 6.29 M | 65.4% | 18.7% |
| 3% | S3-FIFO (current) | 0.9689 | 0.9666 | -0.23 | 16.81 M | 5.37 M | 68.0% | 20.8% |
| 3% | LRU | 0.9682 | 0.9661 | -0.22 | 16.29 M | 5.17 M | 68.3% | 20.8% |
| 3% | SIEVE | 0.9686 | 0.9663 | -0.23 | 16.59 M | 5.31 M | 68.0% | 20.6% |
| 3% | W-TinyLFU | 0.9678 | 0.9657 | -0.22 | 16.83 M | 5.44 M | 67.7% | 20.3% |
| 10% | S3-FIFO (current) | 0.9726 | 0.9702 | -0.24 | 15.20 M | 4.63 M | 69.6% | 22.2% |
| 10% | LRU | 0.9719 | 0.9695 | -0.23 | 14.83 M | 4.48 M | 69.8% | 22.3% |
| 10% | SIEVE | 0.9723 | 0.9699 | -0.24 | 15.05 M | 4.56 M | 69.7% | 22.1% |
| 10% | W-TinyLFU | 0.9716 | 0.9693 | -0.24 | 15.15 M | 4.75 M | 68.6% | 21.6% |

### Against the week's target

The target is at least 40% fewer disk writes for under 1 point of byte hit ratio.

- **meta_rnha:** 69 to 78% fewer writes at every size and policy, for 0.35 to 0.43 points, and 0.55 and 0.96 for W-TinyLFU at 0.3% and 0.1%. Bytes written drop 12 to 20%: most bytes are large objects, which bypass the filter.
- **meta_reag:** 60 to 70% fewer writes, for 0.11 to 0.42 points; 15 to 22% fewer bytes written.
- **wiki_2019t:** 42 to 83% fewer writes from 0.3% up, and at 0.1% 35.5 to 36.7%, short of 40%: in a cache that small most objects are evicted before their next request, which the filter then remembers and writes. Byte hit ratio moves by -0.47 to +0.41 points for S3-FIFO, SIEVE and W-TinyLFU, and LRU gains 2 to 4 points, since the filter keeps one-hit objects from flushing it.

So the target holds on all three traces at 0.3% of the footprint and above, and on the two Meta traces at every size; on wiki_2019t at 0.1% the loss is within bounds but the cut is 37%.

The bypass is what keeps the Meta losses under a point. With `--admission-bypass none`, so that large objects wait for their second request too, the loss is 1.3 to 1.9 points on meta_reag and 1.6 to 2.1 on meta_rnha, for 31 to 44% fewer bytes written ([data/eviction/meta_reag_nobypass.json](data/eviction/meta_reag_nobypass.json), [meta_rnha_nobypass.json](data/eviction/meta_rnha_nobypass.json)).
