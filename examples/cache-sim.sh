#!/usr/bin/env bash
# Eviction on a real trace: downloads two small public cache traces from
# libCacheSim's repository, pinned to one commit and checked by SHA-256,
# and replays them with the release cache_sim through every policy at five
# cache sizes, write-through and with the disk tier's second-hit admission.
# Each step prints the table and fails the script if the simulator's output
# is not what the step says. docs/benchmarks/eviction.md has the same runs
# on three public CDN traces of 45 to 208 million requests.
#
#   examples/cache-sim.sh             the two pinned traces
#   examples/cache-sim.sh TRACE [ARG] your own trace instead, with any extra
#                                     cache_sim options (--format csv, ...)
#
# Downloads are kept in $CACHE_SIM_TRACES (default target/cache-sim) and
# reused while their checksum matches.
set -euo pipefail

cd "$(dirname "$0")/.."
TRACES=${CACHE_SIM_TRACES:-target/cache-sim}
SIM=target/release/cache_sim
SIZES=0.1%,0.3%,1%,3%,10%
POLICIES=(s3fifo lru sieve wtinylfu)
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

fail() { echo "FAIL: $*" >&2; exit 1; }
step() { printf '\n== %s\n' "$*"; }
ok() { echo "   ok: $*"; }

# One commit of libCacheSim's develop branch; its data/ directory
# holds the sample traces its own tests use.
LIBCACHESIM=https://raw.githubusercontent.com/1a1a11a/libCacheSim/4b66d9779f93ca9a9ead72b484fdaf754cbfd809/data
# CloudPhysics block I/O, oracleGeneral: 113,872 requests for 48,974
# objects, 1.9 GiB of them, 2.7 MB to download.
ORACLE_URL=$LIBCACHESIM/cloudPhysicsIO.oracleGeneral.bin
ORACLE_SHA=65438dd7b2d3dec7ffe8a5c9348045da92de3311f339b7b59c9a0a44e6050dea
# Twitter's in-memory cache, cluster 52, CSV (time, object, size,
# next_access_vtime): the first 8 MiB of the 36 MiB file, cut to whole
# lines, which is 200,000 requests.
CSV_URL=$LIBCACHESIM/twitter_cluster52.csv
CSV_BYTES=8388608
CSV_SHA=a00ef21c3ee19076a37260b30f95d84dd9bf4b52cdba49a40402ccc9c5f94f66

# fetch <url> <file> <sha256> [bytes]: downloads the url, or only its first
# bytes, unless the file is already there with that checksum.
fetch() {
    local url=$1 file=$2 sha=$3 bytes=${4:-}
    if [[ -f $file ]] && echo "$sha  $file" | sha256sum -c --status; then
        echo "   $file (cached)"
        return
    fi
    mkdir -p "$(dirname "$file")"
    if [[ -n $bytes ]]; then
        # head keeps the length right should a server ignore the range.
        curl -fsSL --retry 3 -r "0-$((bytes - 1))" "$url" | head -c "$bytes" >"$file.part" || true
    else
        curl -fsSL --retry 3 -o "$file.part" "$url"
    fi
    echo "$sha  $file.part" | sha256sum -c --status || fail "$url: SHA-256 is not $sha"
    mv "$file.part" "$file"
    echo "   $file ($(wc -c <"$file" | tr -d ' ') bytes)"
}

# check_table <csv> <label> <modes>: a row for every policy at every size,
# once per admission mode.
check_table() {
    local csv=$1 label=$2 admissions=$3
    local rows want
    rows=$(($(wc -l <"$csv") - 1))
    want=$((${#POLICIES[@]} * 5 * admissions))
    ((rows == want)) || fail "$label: $rows result rows, not $want"
    ok "$label: ${#POLICIES[@]} policies x 5 sizes x $admissions admission modes"
}

# write_cut <csv> <label>: prints the write cut per policy and size, and
# fails unless second-hit stores fewer objects than write-through for each.
write_cut() {
    local csv=$1 label=$2
    # policy,admission,size,cache_bytes,requests,hits,hit_ratio,bytes,
    # hit_bytes,byte_hit_ratio,writes,write_bytes
    awk -F, -v label="$label" '
        NR == 1 { next }
        $2 == "all" { w[$1 "," $3] = $11; b[$1 "," $3] = $10; next }
        { k = $1 "," $3; s[k] = $11; sb[k] = $10; order[++n] = k; pol[k] = $1; size[k] = $3 }
        END {
            printf "   %-9s %5s %13s %12s %12s %16s\n", "policy", "size", "writes, all", "second-hit", "fewer writes", "byte hit change"
            bad = 0
            for (i = 1; i <= n; i++) {
                k = order[i]
                if (!(k in w)) { print "   no write-through row for " k; bad = 1; continue }
                cut = w[k] ? 100 * (w[k] - s[k]) / w[k] : 0
                printf "   %-9s %5s %13d %12d %11.1f%% %+15.2f\n", pol[k], size[k], w[k], s[k], cut, 100 * (sb[k] - b[k])
                if (s[k] >= w[k]) { print "   " label ": second-hit did not cut writes for " k; bad = 1 }
            }
            exit bad
        }' "$csv" || fail "$label: second-hit admission did not cut writes everywhere"
    ok "$label: second-hit admission writes less for every policy and size"
}

step "Build cache_sim"
cargo build --release --quiet -p edgefront-cache --bin cache_sim
ok "$SIM"

if (($# > 0)); then
    TRACE=$1
    shift
    step "Policies on $TRACE at $SIZES of its footprint"
    "$SIM" -s "$SIZES" --admission all,second-hit "$@" "$TRACE"
    "$SIM" -s "$SIZES" --admission all,second-hit --output csv "$@" "$TRACE" >"$WORK/own.csv" 2>/dev/null
    step "Disk admission on $TRACE"
    write_cut "$WORK/own.csv" "$TRACE"
    exit 0
fi

step "1. Download two small public traces"
fetch "$ORACLE_URL" "$TRACES/cloudPhysicsIO.oracleGeneral.bin" "$ORACLE_SHA"
fetch "$CSV_URL" "$TRACES/twitter_cluster52.8MiB.csv.part" "$CSV_SHA" "$CSV_BYTES"
# The range ends mid-line, and a cut line would read as another request, so
# keep the whole ones. The first line is a # comment, which it skips.
awk -v n=200001 'NR <= n' "$TRACES/twitter_cluster52.8MiB.csv.part" >"$WORK/twitter.csv"
ORACLE=$TRACES/cloudPhysicsIO.oracleGeneral.bin
TWITTER=$WORK/twitter.csv

step "2. The policy table: CloudPhysics block I/O (oracleGeneral) at $SIZES of the footprint"
"$SIM" -s "$SIZES" "$ORACLE"
"$SIM" -s "$SIZES" --admission all,second-hit --output csv "$ORACLE" >"$WORK/oracle.csv" 2>/dev/null
check_table "$WORK/oracle.csv" "cloudPhysicsIO" 2
grep -q '^s3fifo,all,10%,[0-9]*,113872,' "$WORK/oracle.csv" || fail "cloudPhysicsIO: not 113,872 requests replayed"
ok "113,872 requests replayed, read one 24-byte record at a time"

step "3. The policy table: Twitter cluster 52 (CSV) at $SIZES of the footprint"
"$SIM" -s "$SIZES" "$TWITTER"
"$SIM" -s "$SIZES" --admission all,second-hit --output csv "$TWITTER" >"$WORK/twitter-out.csv" 2>/dev/null
check_table "$WORK/twitter-out.csv" "twitter_cluster52" 2
grep -q '^s3fifo,all,10%,[0-9]*,200000,' "$WORK/twitter-out.csv" || fail "twitter_cluster52: not 200,000 requests replayed"
ok "200,000 requests replayed from CSV, the default time,id,size columns"
# On a cache trace, S3-FIFO should beat LRU at every size, as it does on
# every Wikimedia size in docs/benchmarks/eviction.md.
awk -F, '
    NR == 1 || $2 != "all" { next }
    { hr[$1 "," $3] = $7; sizes[$3] = 1 }
    END { for (s in sizes) if (hr["s3fifo," s] <= hr["lru," s]) { print "   s3fifo <= lru at " s; exit 1 } }' \
    "$WORK/twitter-out.csv" || fail "twitter_cluster52: S3-FIFO did not beat LRU at every size"
ok "S3-FIFO, the memory tier's default, has a higher hit ratio than LRU at every size"

step "4. Disk admission: what second-hit saves the disk tier"
echo "   cloudPhysicsIO:"
write_cut "$WORK/oracle.csv" "cloudPhysicsIO"
echo "   twitter_cluster52:"
write_cut "$WORK/twitter-out.csv" "twitter_cluster52"

printf '\nThe store runs s3fifo, sieve or wtinylfu: cache.eviction at start, PUT /eviction while it serves.\n'
