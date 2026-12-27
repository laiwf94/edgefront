#!/usr/bin/env bash
# Multi-disk read scaling: the same disk-read workload on a node with one
# disk and on a node with four, each disk a block device of its own read
# at the same capped bandwidth, with the page cache out of the way. Prints
# both runs and the ratio of their hit bytes per second, and fails below
# MIN_RATIO (docs/benchmarks/disk-read.md).
#
# Each disk is a loop device over a sparse file on the host, formatted
# ext4, with read-ahead off so a read costs the device only the bytes it
# asks for. The node runs in a cgroup that caps every disk's reads at
# RATE_MIB MiB/s (cgroup v2 io.max, or v1 blkio.throttle.read_bps_device)
# and its memory, page cache included, at MEMORY_MIB MiB, far below the
# objects' total, so a hit is a read of the device and not of memory the
# kernel kept. The node's own memory tier is 1 MiB for the same reason.
#
# Per configuration: the node starts outside the cgroup and is filled with
# OBJECTS objects of SIZE bytes, one request at a time, until every one is
# on a disk; the page cache is dropped; the node is moved into the cgroup;
# and `edgefront-bench disk-read` keeps STREAMS requests for objects drawn
# uniformly on the wire for DURATION after WARMUP. The device bytes read
# during the run are taken from /sys/block/loopN/stat beside it.
#
# Needs root (loop devices, mounts, cgroups, drop_caches) and the release
# binaries: cargo build --release --bin edgefront --bin edgefront-bench.
# Usage: sudo bench/disk-read.sh [OUT_DIR]
set -euo pipefail

cd "$(dirname "$0")/.."
OUT=${1:-target/bench/disk-read}
DISKS=${DISKS:-4}
OBJECTS=${OBJECTS:-6144}
SIZE=${SIZE:-65536}
RATE_MIB=${RATE_MIB:-16}
STREAMS=${STREAMS:-32}
WARMUP=${WARMUP:-3s}
DURATION=${DURATION:-20s}
MEMORY_MIB=${MEMORY_MIB:-64}
MIN_RATIO=${MIN_RATIO:-3.5}
# Each disk's image and the node's limit on it: room for every object on
# one disk, so neither run evicts.
IMAGE_MIB=${IMAGE_MIB:-1024}
DISK_MAX_BYTES=$((IMAGE_MIB * 3 / 4 * 1024 * 1024))
BIN=${BIN:-target/release}
ORIGIN=127.0.0.1:9610
PROXY=127.0.0.1:8611
ADMIN=127.0.0.1:9611
CGROUP_NAME=edgefront-disk-read
export CACHET_LOG=${CACHET_LOG:-warn}

[[ $(id -u) == 0 ]] || { echo "bench/disk-read.sh needs root" >&2; exit 2; }
for b in edgefront edgefront-bench; do
    [[ -x $BIN/$b ]] || { echo "$BIN/$b is missing: cargo build --release --bin $b" >&2; exit 2; }
done
# The node stores an object whole up to half its max_object_bytes, which
# must fit the 1 MiB memory tier.
(( SIZE <= 262144 )) || { echo "SIZE must be at most 256 KiB" >&2; exit 2; }
(( OBJECTS * SIZE <= DISK_MAX_BYTES )) || { echo "the objects do not fit one disk" >&2; exit 2; }
(( OBJECTS * SIZE >= 4 * MEMORY_MIB * 1024 * 1024 )) \
    || { echo "the objects must be at least 4 times MEMORY_MIB, or memory serves the reads" >&2; exit 2; }

WORK=$(mktemp -d)
LOOPS=()
MOUNTS=()
CGROUPS=()
PROCS=
NODE_PID=
ORIGIN_PID=
mkdir -p "$OUT"

fail() { echo "FAIL: $*" >&2; exit 1; }

stop_node() {
    if [[ -n $NODE_PID ]]; then
        kill "$NODE_PID" 2>/dev/null || true
        wait "$NODE_PID" 2>/dev/null || true
        NODE_PID=
    fi
}

teardown_disks() {
    stop_node
    for m in "${MOUNTS[@]}"; do umount "$m" 2>/dev/null || true; done
    for l in "${LOOPS[@]}"; do losetup -d "$l" 2>/dev/null || true; done
    for c in "${CGROUPS[@]}"; do rmdir "$c" 2>/dev/null || true; done
    MOUNTS=()
    LOOPS=()
    CGROUPS=()
    rm -f "$WORK"/*.img
}

cleanup() {
    teardown_disks
    [[ -n $ORIGIN_PID ]] && { kill "$ORIGIN_PID" 2>/dev/null || true; wait "$ORIGIN_PID" 2>/dev/null || true; }
    rm -rf "$WORK"
}
trap cleanup EXIT

wait_for() {
    for _ in $(seq 100); do
        curl -fsS "$1" >/dev/null 2>&1 && return 0
        sleep 0.1
    done
    fail "timed out waiting for $1"
}

# A field of the node's GET /disks: a python3 expression over `d`.
disks() {
    curl -fsS "http://$ADMIN/disks" | python3 -c "import json, sys; d = json.load(sys.stdin); print($1)"
}
held() { disks 'sum(x["objects"] for x in d["disks"])'; }

# Sectors read from the loop devices so far, in bytes.
device_bytes() {
    local total=0 l
    for l in "${LOOPS[@]}"; do
        total=$((total + $(awk '{print $3}' "/sys/block/${l#/dev/}/stat") * 512))
    done
    echo "$total"
}

# $1 disks as loop devices, mounted under $WORK/<config>/disk-<i>.
make_disks() {
    local n=$1 i loop dir
    for ((i = 0; i < n; i++)); do
        truncate -s "${IMAGE_MIB}M" "$WORK/disk-$n-$i.img"
        loop=$(losetup --direct-io=on -f --show "$WORK/disk-$n-$i.img")
        LOOPS+=("$loop")
        mkfs.ext4 -q -F -E lazy_itable_init=0,lazy_journal_init=0 "$loop"
        dir=$WORK/$n/disk-$i
        mkdir -p "$dir"
        mount -o noatime "$loop" "$dir"
        MOUNTS+=("$dir")
        echo 0 >"/sys/block/${loop#/dev/}/queue/read_ahead_kb"
    done
}

# The cgroup the node is measured in: every loop device's reads capped at
# RATE_MIB MiB/s, memory at MEMORY_MIB MiB. Sets PROCS to the cgroup.procs
# files a process is moved in with.
make_cgroup() {
    local bps=$((RATE_MIB * 1024 * 1024)) mem=$((MEMORY_MIB * 1024 * 1024)) l dev
    if [[ -f /sys/fs/cgroup/cgroup.controllers ]]; then
        local cg=/sys/fs/cgroup/$CGROUP_NAME
        for c in io memory; do
            grep -qw "$c" /sys/fs/cgroup/cgroup.subtree_control \
                || echo "+$c" >/sys/fs/cgroup/cgroup.subtree_control
        done
        # A run that was killed may have left it; a fresh one has no old limits.
        rmdir "$cg" 2>/dev/null || true
        mkdir "$cg"
        CGROUPS+=("$cg")
        for l in "${LOOPS[@]}"; do
            dev=$(cat "/sys/block/${l#/dev/}/dev")
            echo "$dev rbps=$bps" >"$cg/io.max"
        done
        echo "$mem" >"$cg/memory.max"
        echo 0 >"$cg/memory.swap.max" 2>/dev/null || true
        PROCS="$cg/cgroup.procs"
    else
        local blk=/sys/fs/cgroup/blkio/$CGROUP_NAME memcg=/sys/fs/cgroup/memory/$CGROUP_NAME
        rmdir "$blk" "$memcg" 2>/dev/null || true
        mkdir "$blk" "$memcg"
        CGROUPS+=("$blk" "$memcg")
        for l in "${LOOPS[@]}"; do
            dev=$(cat "/sys/block/${l#/dev/}/dev")
            echo "$dev $bps" >"$blk/blkio.throttle.read_bps_device"
        done
        echo "$mem" >"$memcg/memory.limit_in_bytes"
        PROCS="$blk/cgroup.procs $memcg/cgroup.procs"
    fi
}

config() {
    local n=$1 i
    cat >"$WORK/node-$n.toml" <<TOML
node_id = "disk-read"
listen = "$PROXY"
admin_listen = "$ADMIN"
[[origins]]
name = "origin"
url = "http://$ORIGIN"
[health]
path = "/__origin/healthz"
[cache]
memory_bytes = 1048576
shards = 1
max_object_bytes = $((4 * SIZE))
[cache.disk]
rebalance_bytes_per_sec = 0
TOML
    for ((i = 0; i < n; i++)); do
        printf '[[cache.disk.devices]]\npath = "%s"\nmax_bytes = %d\n' "$WORK/$n/disk-$i" "$DISK_MAX_BYTES" >>"$WORK/node-$n.toml"
    done
}

# One configuration of $1 disks: fills, measures, writes $OUT/disks-$1.json.
measure() {
    local n=$1 fill got p before after
    echo "== $n disk(s): $OBJECTS objects of $SIZE B, reads capped at $RATE_MIB MiB/s a disk, memory at $MEMORY_MIB MiB"
    make_disks "$n"
    config "$n"
    "$BIN/edgefront" --config "$WORK/node-$n.toml" &
    NODE_PID=$!
    wait_for "http://$ADMIN/healthz"
    # The node skips a write that finds its disk's write queue full, as a
    # cache may (#288), and even one connection outruns the queue; the
    # next pass's misses are exactly the objects skipped.
    for pass in 1 2 3 4 5 6; do
        fill=$("$BIN/edgefront-bench" disk-fill --target "$PROXY" --objects "$OBJECTS" --size "$SIZE")
        echo "   fill pass $pass: $fill"
        for _ in $(seq 100); do
            [[ $(held) == "$OBJECTS" ]] && break
            sleep 0.1
        done
        got=$(held)
        [[ $got == "$OBJECTS" ]] && break
    done
    [[ $got == "$OBJECTS" ]] || fail "the disks hold $got objects, not $OBJECTS, after six passes"
    disks '"\n".join("   disk {disk}: {objects:>6} objects {bytes:>11} bytes".format(**x) for x in d["disks"])'
    sync
    echo 3 >/proc/sys/vm/drop_caches
    make_cgroup
    for p in $PROCS; do echo "$NODE_PID" >"$p"; done
    before=$(device_bytes)
    "$BIN/edgefront-bench" disk-read --target "$PROXY" --objects "$OBJECTS" --size "$SIZE" \
        --streams "$STREAMS" --warmup "$WARMUP" --duration "$DURATION" --json "$OUT/disks-$n.json" >/dev/null
    after=$(device_bytes)
    python3 - "$OUT/disks-$n.json" "$((after - before))" "$WARMUP" "$DURATION" <<'PY'
import json, re, sys
path, device, warmup, duration = sys.argv[1], int(sys.argv[2]), sys.argv[3], sys.argv[4]
secs = lambda t: float(re.match(r"[\d.]+", t).group()) * (1e-3 if t.endswith("ms") else 1)
m = json.load(open(path))
m["device_read_bytes"] = device
m["device_read_bytes_per_sec"] = device / (secs(warmup) + secs(duration))
json.dump(m, open(path, "w"), indent=2)
mib = 1024 * 1024
print(f"   hits {m['hit_bytes_per_sec'] / mib:.1f} MiB/s ({m['requests_per_sec']:.0f} requests/s, "
      f"{m['hits']} of {m['ok']} hits, {m['errors']} errors); devices read "
      f"{m['device_read_bytes_per_sec'] / mib:.1f} MiB/s over the run")
PY
    teardown_disks
}

"$BIN/edgefront-bench" origin --listen "$ORIGIN" >/dev/null &
ORIGIN_PID=$!
wait_for "http://$ORIGIN/__origin/healthz"

measure 1
measure "$DISKS"

{
    echo "Kernel $(uname -r), $(sed -n 's/^model name[[:space:]]*: //p' /proc/cpuinfo | head -1), $(nproc) CPUs."
    echo "$OBJECTS objects of $SIZE B, $STREAMS streams, $WARMUP warm-up then $DURATION measured;"
    echo "each disk's reads capped at $RATE_MIB MiB/s, the node's memory at $MEMORY_MIB MiB."
    echo
    "$BIN/edgefront-bench" disk-scaling --one "$OUT/disks-1.json" --many "$OUT/disks-$DISKS.json" \
        --disks "$DISKS" --json "$OUT/scaling.json"
} | tee "$OUT/report.md"
"$BIN/edgefront-bench" disk-scaling --one "$OUT/disks-1.json" --many "$OUT/disks-$DISKS.json" \
    --disks "$DISKS" --min "$MIN_RATIO" >/dev/null
echo "ok: $DISKS disks reach at least $MIN_RATIO times one disk's read throughput"
