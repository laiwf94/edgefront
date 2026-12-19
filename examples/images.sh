#!/usr/bin/env bash
# Image variants live: the release binary with [cache.images] in front of
# the example origin. One 1600 x 1067 JPEG is asked for at width=800 by three
# clients, one that takes AVIF, one that takes WebP and one that takes only
# JPEG. Each step prints the format, the size in pixels and bytes, and the
# Cache-Status, and fails the script if the cache did not behave as
# described: each variant is made once from one origin fetch, a repeat is a
# hit with no transform, and purging the source purges its variants.
# tests/image.rs runs the same behaviour as tests.
set -euo pipefail

cd "$(dirname "$0")/.."
ORIGIN=127.0.0.1:9500
NODE=127.0.0.1:8501
ADMIN=127.0.0.1:9501
WORK=$(mktemp -d)
SOURCE=/img/landscape.jpg
export CACHET_LOG=${CACHET_LOG:-warn}
export CACHET_ADMIN_TOKEN=images-demo-token

cleanup() {
    for pid in ${NODE_PID:-} ${ORIGIN_PID:-}; do
        kill "$pid" 2>/dev/null || true
        wait "$pid" 2>/dev/null || true
    done
    rm -rf "$WORK"
}
trap cleanup EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }
step() { printf '\n== %s\n' "$*"; }
ok() { echo "   ok: $*"; }

wait_for() {
    for _ in $(seq 100); do
        curl -fsS "$1" >/dev/null 2>&1 && return 0
        sleep 0.1
    done
    fail "timed out waiting for $1"
}

# The Accept headers of the three clients.
declare -A ACCEPT=(
    [avif]="image/avif,image/webp,image/apng,image/*,*/*;q=0.8"
    [webp]="image/webp,image/*;q=0.8"
    [jpeg]="image/jpeg"
)

# header <name> <field>: the field's first value, empty when it is absent.
header() { { grep -i "^$2:" "$WORK/$1.h" || true; } | head -1 | cut -d' ' -f2- | tr -d '\r'; }
size() { wc -c <"$WORK/$1" | tr -d ' '; }
# pixels <name>: "WxH" read from the body's own header: the ispe property of
# an AVIF, the VP8, VP8L or VP8X chunk of a WebP, the SOF marker of a JPEG.
pixels() {
    python3 - "$WORK/$1" <<'PY'
import struct, sys
b = open(sys.argv[1], "rb").read()
if b[4:8] == b"ftyp":
    i = b.index(b"ispe")
    w, h = struct.unpack(">II", b[i + 8:i + 16])
elif b[:4] == b"RIFF" and b[8:12] == b"WEBP":
    kind, d = b[12:16], b[20:]
    if kind == b"VP8 ":
        w, h = (struct.unpack("<H", d[6:8])[0] & 0x3FFF), (struct.unpack("<H", d[8:10])[0] & 0x3FFF)
    elif kind == b"VP8L":
        v = struct.unpack("<I", d[1:5])[0]
        w, h = (v & 0x3FFF) + 1, ((v >> 14) & 0x3FFF) + 1
    else:
        w = int.from_bytes(d[4:7], "little") + 1
        h = int.from_bytes(d[7:10], "little") + 1
elif b[:2] == b"\xff\xd8":
    i = 2
    while True:
        marker, length = b[i + 1], struct.unpack(">H", b[i + 2:i + 4])[0]
        if marker in (0xC0, 0xC1, 0xC2):
            h, w = struct.unpack(">HH", b[i + 5:i + 9])
            break
        i += 2 + length
else:
    sys.exit("not an AVIF, WebP or JPEG")
print(f"{w}x{h}")
PY
}
# fetch <name> <target> [accept]: saves the body to $WORK/<name> and its
# headers to $WORK/<name>.h, and prints what came back.
fetch() {
    local name=$1 target=$2 accept=${3:-} label="no Accept"
    local args=()
    if [[ -n $accept ]]; then
        args+=(-H "Accept: $accept")
        label="takes $name"
    fi
    curl -fsS "${args[@]}" -D "$WORK/$name.h" -o "$WORK/$name" "http://$NODE$target"
    printf '   GET %-32s %-12s -> %-10s %-9s %6d bytes  %s\n' "$target" "($label)" \
        "$(header "$name" content-type)" "$(pixels "$name")" "$(size "$name")" "$(header "$name" cache-status)"
}
# metric <series>: the value of one series on /metrics, 0 when it is absent.
metric() {
    local text
    text=$(curl -fsS "http://$ADMIN/metrics")
    awk -v s="$1" '$1 == s { print $2; found = 1 } END { if (!found) print 0 }' <<<"$text"
}
origin_fetches() {
    curl -fsS "http://$ORIGIN/stats" | python3 -c "import json,sys; print(json.load(sys.stdin).get('$SOURCE', 0))"
}

cat >"$WORK/node.toml" <<TOML
node_id = "edge"
listen = "$NODE"
admin_listen = "$ADMIN"
[[origins]]
name = "origin"
url = "http://$ORIGIN"
[cache.images]
enabled = true
TOML

cargo build --release --quiet -p edgefront --bin edgefront
cargo build --release --quiet -p cachet --example origin
target/release/examples/origin "$ORIGIN" >/dev/null &
ORIGIN_PID=$!
wait_for "http://$ORIGIN/healthz"
target/release/edgefront --config "$WORK/node.toml" &
NODE_PID=$!
wait_for "http://$ADMIN/healthz"

step "1. One image, width=800, for three clients: each format made once"
fetch source "$SOURCE"
for f in avif webp jpeg; do
    fetch "$f" "$SOURCE?width=800" "${ACCEPT[$f]}"
    [[ $(header "$f" content-type) == "image/$f" ]] || fail "accept $f should give image/$f"
    [[ $(pixels "$f") == 800x534 ]] || fail "the $f variant should be 800x534, got $(pixels "$f")"
    [[ $(header "$f" cache-status) == *"; stored; detail=image-transform" ]] ||
        fail "the $f variant should be made and stored"
    [[ $(header "$f" vary) == accept ]] || fail "Vary should be accept, got $(header "$f" vary)"
done
[[ $(origin_fetches) == 1 ]] || fail "the source should have reached the origin once"
[[ $(metric cachet_image_transforms_total'{format="avif"}') == 1 ]] || fail "one AVIF transform"
ok "AVIF, WebP and JPEG at 800x534, transformed from one origin fetch of the source"

step "2. The same three requests again: hits, with no decode"
for f in avif webp jpeg; do
    cp "$WORK/$f" "$WORK/$f.first"
    fetch "$f" "$SOURCE?width=800" "${ACCEPT[$f]}"
    [[ $(header "$f" cache-status) == "edge; hit; ttl="* ]] || fail "the $f variant should be a hit"
    cmp -s "$WORK/$f" "$WORK/$f.first" || fail "the $f hit should be the stored variant, byte for byte"
done
TRANSFORMS=$(curl -fsS "http://$ADMIN/metrics" | awk '$1 ~ /^cachet_image_transforms_total/ { n += $2 } END { print n + 0 }')
[[ $TRANSFORMS == 3 ]] || fail "hits should make no transform, got $TRANSFORMS in all"
ok "three hits; still 3 transforms and 1 origin fetch"

step "3. Bytes saved"
python3 - "$(size source)" "$(size avif)" "$(size webp)" "$(size jpeg)" <<'PY'
import sys
source, avif, webp, jpeg = map(int, sys.argv[1:])
print(f"   source JPEG 1600x1067 {source:>7} bytes")
print(f"   JPEG at 800x534       {jpeg:>7} bytes  ({100 * (1 - jpeg / source):.1f}% under the source)")
for name, n in (("AVIF", avif), ("WebP", webp)):
    print(f"   {name} at 800x534       {n:>7} bytes  ({100 * (1 - n / source):.1f}% under the source, {100 * (1 - n / jpeg):.1f}% under JPEG at 800x534)")
if not avif < webp < jpeg < source:
    sys.exit("expected AVIF < WebP < JPEG at 800 px < the source")
PY
ok "AVIF is the smallest, then WebP, then JPEG at the same width"

step "4. Purging the source purges its variants"
result=$(curl -fsS -X POST -H "authorization: Bearer $CACHET_ADMIN_TOKEN" \
    -d "{\"urls\": [\"http://$NODE$SOURCE\"]}" "http://$ADMIN/purge")
echo "   POST /purge {\"urls\": [\"http://$NODE$SOURCE\"]} -> $result"
fetch avif "$SOURCE?width=800" "${ACCEPT[avif]}"
[[ $(header avif cache-status) == *"fwd=miss"*"; stored; detail=image-transform" ]] ||
    fail "the AVIF variant should be made again after the purge"
[[ $(origin_fetches) == 2 ]] || fail "the source should have been fetched again"
ok "the variant was gone and was made again from a fresh fetch of the source"

step "5. What the transforms cost (/metrics)"
curl -fsS "http://$ADMIN/metrics" |
    grep -E '^cachet_image_(transforms_total|source_bytes_total|output_bytes_total|saved_bytes_total|transform_cpu_seconds_(sum|count)|refused_total)' |
    grep -v ' 0$' | sed 's/^/   /'

printf '\nAll five steps behaved as described.\n'
