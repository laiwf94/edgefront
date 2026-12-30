#!/usr/bin/env bash
# The multi-disk storage engine live: the release binary with four disks in
# front of the example origin, under steady load from
# examples/multidisk/load.py. One disk fails, is repaired and put back, and
# a fifth is added, all while the load runs. Each step prints what the node
# and the origin report and fails the script if the disks did not behave as
# described. tests/multidisk.rs checks the same behaviour in-process.
#
# A disk fails for real here, not through a test hook: its directory is
# swapped for a plain file, so every open under it fails with ENOTDIR, the
# way a drive that has dropped off the bus fails every request.
#
# The node has no way to add a disk while it runs, so the fifth disk is
# added the way an operator would: the node is stopped, the disk is listed
# in the config and the node is started again, warm from its index
# snapshots. The load keeps running through the restart; requests made
# while no listener is up are counted apart from answers.
set -euo pipefail

cd "$(dirname "$0")/.."
ORIGIN=127.0.0.1:9500
PROXY=127.0.0.1:8501
ADMIN=127.0.0.1:9501
OBJECTS=${OBJECTS:-24000}
# Disk directories are relative to the checkout, so every run gives each
# disk the same placement seed (its path) and places objects the same way.
DISKS=target/multidisk-demo
WORK=$(mktemp -d)
export CACHET_ADMIN_TOKEN=multidisk-demo-token
export CACHET_LOG=${CACHET_LOG:-warn}

cleanup() {
    touch "$WORK/stop"
    for pid in ${LOAD_PID:-} ${NODE_PID:-} ${ORIGIN_PID:-}; do
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    done
    rm -rf "$WORK" "$DISKS"
}
trap cleanup EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }
step() { printf '\n== %s\n' "$*"; }
ok() { echo "   ok: $*"; }
now() { python3 -c 'import time; print(time.monotonic())'; }
since() { python3 -c "import time; print(f'{(time.monotonic() - $1) * 1000:.0f}')"; }

wait_for() {
    for _ in $(seq 100); do
        curl -fsS "$1" >/dev/null 2>&1 && return 0
        sleep 0.1
    done
    fail "timed out waiting for $1"
}

origin_total() {
    curl -fsS "http://$ORIGIN/stats" | python3 -c 'import json, sys; print(sum(json.load(sys.stdin).values()))'
}

# The origin's requests per path, saved to file $1.
origin_stats() { curl -fsS "http://$ORIGIN/stats" >"$1"; }

# A field of GET /disks: python3 expression over `d`, the parsed body.
disks() {
    curl -fsS "http://$ADMIN/disks" | python3 -c "import json, sys; d = json.load(sys.stdin); print($1)"
}

phase() { echo "$1" >"$WORK/phase"; }

# Writes skipped so far because their disk's write queue was full.
skipped_writes() {
    curl -fsS "http://$ADMIN/metrics" | awk '$1 ~ /^cachet_disk_queue_rejected_total\{.*queue="write"/ { n += $2 } END { print n + 0 }'
}

# Objects on no disk. An object only memory held when its disk failed is
# one: when memory evicts it, it is a miss and is fetched again.
absent() { echo $((OBJECTS - $(disks 'sum(x["objects"] for x in d["disks"])'))); }

# The node's config with disks 0 to $1 - 1, 64 MiB each. Memory is kept to
# 1 MiB so nearly every hit is read from a disk. Moves are capped at
# 4 MiB/s so each rebalance lasts a few seconds under the load.
config() {
    cat >"$WORK/node.toml" <<TOML
node_id = "multidisk"
listen = "$PROXY"
admin_listen = "$ADMIN"
[[origins]]
name = "origin"
url = "http://$ORIGIN"
[cache]
memory_bytes = 1048576
shards = 4
max_object_bytes = 65536
[cache.disk]
rebalance_bytes_per_sec = 4194304
TOML
    for ((d = 0; d < $1; d++)); do
        printf '[[cache.disk.devices]]\npath = "%s/disk-%d"\nmax_bytes = 67108864\n' "$DISKS" "$d" >>"$WORK/node.toml"
    done
}

start_node() {
    target/release/edgefront --config "$WORK/node.toml" &
    NODE_PID=$!
    wait_for "http://$ADMIN/healthz"
}

# Waits for the rebalance pass to finish; prints its line from GET /disks.
wait_rebalance() {
    for _ in $(seq 600); do
        [[ $(disks 'd["rebalance"]["state"]') == done ]] && break
        sleep 0.1
    done
    [[ $(disks 'd["rebalance"]["state"]') == done ]] || fail "the rebalance did not finish in 60 s"
}

# Counts of one phase of the load, as "name=count" words.
load_counts() {
    python3 -c "import json; c = json.load(open('$WORK/load.json')).get('$1', {}); print(' '.join(f'{k}={v}' for k, v in sorted(c.items())))"
}

# Fails unless every answer of phase $1 was a 200.
all_200() {
    python3 - "$WORK/load.json" "$1" <<'PY' || fail "phase $2 had answers other than 200: $(load_counts "$1")"
import json, sys
c = json.load(open(sys.argv[1])).get(sys.argv[2], {})
bad = {k: v for k, v in c.items() if k not in ("200", "hit", "miss", "refused")}
sys.exit(1 if bad or c.get("200", 0) == 0 else 0)
PY
}

rm -rf "$DISKS"
mkdir -p "$DISKS"
cargo build --release --quiet -p edgefront --bin edgefront
cargo build --release --quiet -p cachet --example origin
target/release/examples/origin "$ORIGIN" >/dev/null &
ORIGIN_PID=$!
wait_for "http://$ORIGIN/healthz"
config 4
start_node

step "1. $OBJECTS objects of 512 B to 4 KiB on four disks: within 5% of even by bytes"
filled=$(python3 examples/multidisk/load.py fill "$PROXY" "$OBJECTS" 16)
echo "   fill: $filled"
python3 -c "import json, sys; c = json.loads(sys.argv[1]); sys.exit(c.get('200') != $OBJECTS)" "$filled" \
    || fail "every object should have been answered 200 once"
# Writes reach the disks through their queues; wait for the last. A write
# whose disk's queue is full is skipped, as a cache may forget, so a slow
# disk (a shared CI runner's) can leave objects off every disk. Those are
# misses on the next pass and are written then; a pass is made again only
# while the node reports skipped writes, so an object missing without one
# still fails the step.
for fill_pass in 1 2 3 4 5; do
    for _ in $(seq 100); do
        [[ $(disks 'sum(x["objects"] for x in d["disks"])') == "$OBJECTS" ]] && break
        sleep 0.1
    done
    held=$(disks 'sum(x["objects"] for x in d["disks"])')
    [[ $held == "$OBJECTS" ]] && break
    skipped=$(skipped_writes)
    (( skipped > 0 )) || break
    echo "   pass $fill_pass left $((OBJECTS - held)) objects off the disks, with $skipped writes skipped so far on full queues: another pass"
    python3 examples/multidisk/load.py fill "$PROXY" "$OBJECTS" 16 >/dev/null
done
[[ $held == "$OBJECTS" ]] || fail "the disks hold $held objects, not $OBJECTS"
disks '"\n".join("   disk {disk}: {objects:>6} objects {bytes:>10} bytes".format(**x) for x in d["disks"])'
spread=$(disks 'max(abs(x["bytes"] / (sum(y["bytes"] for y in d["disks"]) / 4) - 1) for x in d["disks"]) * 100')
printf '   furthest disk from even: %.2f%% by bytes\n' "$spread"
python3 -c "import sys; sys.exit(not $spread < 5)" || fail "a disk is ${spread}% from even, over 5%"
ok "every object on disk, spread within 5%"

# The load from here on: 8 clients asking for random objects, without a
# pause, until the end.
phase steady
python3 examples/multidisk/load.py load "$PROXY" "$OBJECTS" 8 "$WORK" &
LOAD_PID=$!
sleep 2

step "2. Disk 2 fails under load: excluded within 1 s, its objects become misses, no 5xx"
origin_stats "$WORK/before-fail.json"
on_disk_2=$(disks 'd["disks"][2]["objects"]')
phase fail
t0=$(now)
mv "$DISKS/disk-2" "$DISKS/disk-2.pulled"
touch "$DISKS/disk-2"
for _ in $(seq 200); do
    [[ $(disks 'd["disks"][2]["state"]') == excluded ]] && break
    sleep 0.005
done
excluded_ms=$(since "$t0")
origin_stats "$WORK/at-exclusion.json"
[[ $(disks 'd["disks"][2]["state"]') == excluded ]] || fail "disk 2 was not excluded"
echo "   disk 2 excluded ${excluded_ms} ms after its directory went away, after $(disks 'd["disks"][2]["errors"]') I/O errors; $(disks 'd["eligible"]') disks in use"
(( excluded_ms < 1000 )) || fail "exclusion took ${excluded_ms} ms, over 1 s"
sleep 2
pass=$(python3 examples/multidisk/load.py fill "$PROXY" "$OBJECTS" 16)
origin_stats "$WORK/after-fail.json"
# Objects the origin was asked for since the failure, and those asked for
# more than once. Disk 2's objects are fetched again, each placed on
# another disk, but an object can be fetched twice: one fetched before the
# exclusion was placed on disk 2, still in use, and its write was lost
# with the disk; and a write behind waits in its disk's queue while 1 MiB
# of memory may evict the object first, so a read in between misses. The
# check is on objects; repeats are printed, split by when the first came.
read -r fetched objects twice later < <(python3 - "$WORK"/{before-fail,at-exclusion,after-fail}.json <<'PY'
import json, sys
before, excluded, after = (json.load(open(p)) for p in sys.argv[1:])
new = {k: n - before.get(k, 0) for k, n in after.items() if n > before.get(k, 0)}
early = {k for k, n in excluded.items() if n > before.get(k, 0)}
twice = {k for k, n in new.items() if n > 1}
print(sum(new.values()), len(new), len(twice & early), len(twice - early))
PY
)
echo "   a pass over every object: $pass"
echo "   origin fetches since the failure: $fetched, for $objects objects; disk 2 held $on_disk_2"
echo "   objects fetched more than once: $twice first fetched before the exclusion, $later after it"
python3 -c "import json, sys; c = json.loads(sys.argv[1]); sys.exit(c.get('200') != $OBJECTS)" "$pass" \
    || fail "every object should have been answered 200"
(( objects <= on_disk_2 && objects * 10 >= on_disk_2 * 9 )) \
    || fail "the origin should have been asked again for disk 2's objects only, about $on_disk_2, not $objects"
ok "only disk 2's objects were fetched again"

step "3. Disk 2 is repaired and included again: its share moves back while serving"
rm "$DISKS/disk-2"
mv "$DISKS/disk-2.pulled" "$DISKS/disk-2"
phase include
before=$(origin_total)
missing=$(absent)
curl -fsS -X POST -H "Authorization: Bearer $CACHET_ADMIN_TOKEN" -d '{"disk": 2}' "http://$ADMIN/disks/include" >/dev/null
wait_rebalance
phase included
echo "   $(disks '"moved {moved_keys} of {planned_keys} planned objects ({moved_bytes} bytes) in {elapsed_secs:.1f} s".format(**d["rebalance"])'); disk 2 holds $(disks 'd["disks"][2]["objects"]')"
[[ $(disks 'd["disks"][2]["state"]') == ok ]] || fail "disk 2 should be in use again"
[[ $(disks 'd["rebalance"]["failed_keys"]') == 0 ]] || fail "a move failed"
fetched=$(( $(origin_total) - before ))
echo "   origin fetches during the move: $fetched, with $missing objects on no disk (only in memory when disk 2 failed)"
(( fetched <= missing )) || fail "every object on a disk should have stayed a hit during the move"
ok "disk 2 is back with its share and every object on a disk stayed a hit"

step "4. A fifth disk is added: at most 1/5 of the objects move, all to it, while serving"
before_counts=$(disks '[x["objects"] for x in d["disks"]]')
before=$(origin_total)
missing=$(absent)
phase restart
# The load reads the phase every 10 ms: let it see this one first.
sleep 0.1
kill -TERM "$NODE_PID"
wait "$NODE_PID" 2>/dev/null || true
t0=$(now)
config 5
start_node
echo "   node back $(since "$t0") ms after it stopped"
phase move
wait_rebalance
phase moved
after_counts=$(disks '[x["objects"] for x in d["disks"]]')
planned=$(disks 'd["rebalance"]["planned_keys"]')
moved=$(disks 'd["rebalance"]["moved_keys"]')
echo "   objects per disk before: $before_counts"
echo "   objects per disk after:  $after_counts"
echo "   $(disks '"moved {moved_keys} of {planned_keys} planned objects ({moved_bytes} bytes) in {elapsed_secs:.1f} s".format(**d["rebalance"])') at 4 MiB/s"
printf '   share moved: %.2f%% (1/5 is 20%%)\n' "$(python3 -c "print($moved / $OBJECTS * 100)")"
# 1/5 of the objects is expected; 21% is about four standard deviations
# of the binomial share above it at 24,000 objects.
(( moved == planned && moved * 100 <= OBJECTS * 21 )) || fail "moved $moved of $planned planned, over 21% of $OBJECTS"
# Objects on no disk before the restart may be fetched and written again,
# to any disk; nothing else may appear or move anywhere but the fifth.
python3 - "$before_counts" "$after_counts" "$moved" "$missing" <<'PY' || fail "objects should only have moved from the four disks to the fifth"
import json, sys
before, after = json.loads(sys.argv[1]), json.loads(sys.argv[2])
moved, missing = int(sys.argv[3]), int(sys.argv[4])
sys.exit(not (
    0 <= after[4] - moved <= missing
    and 0 <= sum(after) - sum(before) <= missing
    and all(a <= b + missing for a, b in zip(after, before))
))
PY
fetched=$(( $(origin_total) - before ))
echo "   origin fetches through the restart and the move: $fetched, with $missing objects on no disk before it"
(( fetched <= missing )) || fail "every object on a disk should have stayed a hit through the restart and the move"
ok "only the fifth disk's share moved, and every object on a disk stayed a hit"

step "5. After it all: every object on a disk is still a hit, and no request got a 5xx"
before=$(origin_total)
missing=$(absent)
pass=$(python3 examples/multidisk/load.py fill "$PROXY" "$OBJECTS" 16)
fetched=$(( $(origin_total) - before ))
echo "   a pass over every object: $pass; origin fetches: $fetched, with $missing objects on no disk"
(( fetched <= missing )) || fail "the origin was asked again for objects on a disk"
touch "$WORK/stop"
wait "$LOAD_PID"
LOAD_PID=
echo "   the load, by phase:"
for p in steady fail include included restart move moved; do
    printf '   %-9s %s\n' "$p" "$(load_counts "$p")"
    all_200 "$p" "$p"
done
python3 - "$WORK/load.json" <<'PY' || fail "only the restart may leave requests without an answer"
import json, sys
c = json.load(open(sys.argv[1]))
sys.exit(any(v.get("refused", 0) for k, v in c.items() if k != "restart"))
PY
ok "every answer was a 200; requests went unanswered only while the node restarted"
