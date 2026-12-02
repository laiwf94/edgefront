#!/usr/bin/env bash
# Envoy asks edgefront for global rate limit decisions, end to end. Each
# step prints what happened and checks it; the script exits non-zero if
# any check fails.
#
#   1. edgefront rls loads an envoyproxy/ratelimit config unchanged
#      (examples/rls_envoy/config/demo.yaml) and answers health checks
#   2. Envoy's global rate limit filter (examples/rls_envoy/envoy.yaml)
#      asks it about every request: 3 a minute per API key, the
#      partner's key unlimited, and the draft RateLimit headers from the
#      answer's quota, duration_until_reset included
#   3. a limit in shadow mode is counted but never refuses
#   4. edgefront's /metrics and Envoy's own stats agree on every answer
#   5. with edgefront stopped Envoy fails open, as configured, and limits
#      again once it is back
#
# Runs on Linux with Docker (Envoy runs in a container on the host's
# network), python3 and curl. EDGEFRONT_BIN names a built binary to use
# instead of building one; crates/edgefront/tests/e2e_rls_envoy.rs runs
# the script that way. The ports are 19400 to 19403 unless RLS_DEMO_PORT
# names the first of four others.
set -euo pipefail
cd "$(dirname "$0")/.."
if [ -z "${EDGEFRONT_BIN:-}" ]; then
    cargo build --release --locked -q -p edgefront --bin edgefront
    EDGEFRONT_BIN=target/release/edgefront
fi
# The Envoy tests/rls_envoy.rs and the benchmark run.
ENVOY=envoyproxy/envoy:v1.39.6@sha256:1fde8efee875e4e4f6a39a90fe49d9338e1caacce5762034ef9fb4bbb9ad6aed
work=$(mktemp -d /tmp/rlsdemo.XXXXXX)
up=${RLS_DEMO_PORT:-19400}
px=$((up + 1))
adm=$((up + 2))
rls=$((up + 3))
envoy=efrls-demo-$$
failures=0
cleanup() {
    docker rm -f "$envoy" >/dev/null 2>&1 || true
    for p in ${rls_pid:-} ${up_pid:-}; do kill "$p" 2>/dev/null || true; done
    rm -rf "$work"
}
trap cleanup EXIT INT TERM
check() {
    if [ "$2" = "$3" ]; then
        echo "  ok    $1: $2"
    else
        echo "  FAIL  $1: got $2, want $3"
        failures=$((failures + 1))
    fi
}
# The status of each of $2 requests to path $3 with API key $1.
burst() {
    local urls=()
    for _ in $(seq "$2"); do urls+=(-o /dev/null "http://127.0.0.1:$px$3"); done
    curl -s -H "x-api-key: $1" -w '%{http_code}\n' "${urls[@]}"
}
# One of edgefront's decision counters.
decisions() {
    curl -s "http://127.0.0.1:$rls/metrics" |
        sed -n "s/^edgefront_decision_requests_total{frontend=\"rls\",outcome=\"$1\"} //p"
}
# One of Envoy's counters; Envoy makes a counter when it first counts.
stat() {
    local v
    v=$(curl -s "http://127.0.0.1:$adm/stats?filter=^$1\$" | sed -n "s/^$1: //p")
    echo "${v:-0}"
}
# The limits count by the minute, as envoyproxy/ratelimit's do, so a
# step that counts starts no later than 45 seconds into one.
fresh_window() {
    local s
    s=$(date -u +%S)
    s=${s#0}
    if [ "$s" -gt 45 ]; then sleep $((61 - s)); fi
}
start_rls() {
    RUNTIME_ROOT="$PWD/examples/rls_envoy" RUNTIME_SUBDIRECTORY= RUNTIME_IGNOREDOTFILES=true \
        LIMIT_RESPONSE_HEADERS_ENABLED=true EDGEFRONT_LOG=info \
        "$EDGEFRONT_BIN" rls --listen "127.0.0.1:$rls" >>"$work/rls.log" 2>&1 &
    rls_pid=$!
    for _ in $(seq 100); do
        [ "$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$rls/healthcheck")" = 200 ] && return
        sleep 0.1
    done
}

python3 examples/http_limits/upstream.py "$up" &
up_pid=$!
echo "1. edgefront rls loads examples/rls_envoy/config/demo.yaml"
start_rls
sed -n 's/.*"stats":"\([^"]*\)".*/   \1/p' "$work/rls.log"
check "health check" "$(curl -s -o /dev/null -w '%{http_code}' "http://127.0.0.1:$rls/healthcheck")" 200
check "the config's limits" "$(grep -c '2 limits, 1 unlimited, 1 in shadow mode' "$work/rls.log")" 1

sed -e "s/@PROXY@/$px/" -e "s/@ADMIN@/$adm/" -e "s/@UPSTREAM@/$up/" -e "s/@RLS@/$rls/" \
    examples/rls_envoy/envoy.yaml >"$work/envoy.yaml"
chmod a+r "$work/envoy.yaml"
docker rm -f "$envoy" >/dev/null 2>&1 || true
docker run -d --name "$envoy" --network host -v "$work/envoy.yaml:/etc/envoy/envoy.yaml:ro" \
    "$ENVOY" envoy -c /etc/envoy/envoy.yaml --concurrency 1 --log-level warn >/dev/null
for _ in $(seq 300); do
    [ "$(curl -s "http://127.0.0.1:$adm/ready" 2>/dev/null)" = LIVE ] && break
    sleep 0.2
done
check "Envoy is ready" "$(curl -s "http://127.0.0.1:$adm/ready")" LIVE

echo
echo "2. through Envoy: 3 requests a minute per API key"
fresh_window
check "key a, 5 requests" "$(burst a 5 / | tr '\n' ' ')" "200 200 200 429 429 "
check "key b has its own 3" "$(burst b 4 / | tr '\n' ' ')" "200 200 200 429 "
check "the partner's key is unlimited" "$(burst partner 10 / | grep -cx 200)" 10
check "no key, no descriptor, no limit" "$(burst '' 5 / | grep -cx 200)" 5
curl -s -D "$work/h" -o /dev/null -H "x-api-key: c" "http://127.0.0.1:$px/"
header() { tr -d '\r' <"$work/h" | sed -n "s/^$1: //Ip"; }
left=$((60 - 10#$(date -u +%S)))
sed -n '/^\(x-\)\{0,1\}ratelimit/Ip' "$work/h" | tr -d '\r' | sed 's/^/   /'
check "RateLimit-Limit (edgefront's headers)" "$(header ratelimit-limit)" 3
check "RateLimit-Remaining" "$(header ratelimit-remaining)" 2
check "X-RateLimit-Limit (Envoy's, from the quota)" "$(header x-ratelimit-limit)" "3, 3;w=60"
check "X-RateLimit-Remaining" "$(header x-ratelimit-remaining)" 2
check "both resets are duration_until_reset" "$(header x-ratelimit-reset)" "$(header ratelimit-reset)"
reset=$(header x-ratelimit-reset)
check "it ends the minute" "$((reset >= left - 1 && reset <= left + 1))" 1

echo
echo "3. /search also has a limit of 2 a minute in shadow mode"
fresh_window
check "key d, 3 searches" "$(burst d 3 /search | tr '\n' ' ')" "200 200 200 "
check "its API key limit still applies" "$(burst d 1 /search)" 429

echo
echo "4. edgefront and Envoy agree"
# 3 + 3 + 10 + 1 + 3 decided OK, 2 + 1 + 1 over the limit; Envoy does
# not ask about the 5 requests without a key.
check "edgefront: decided OK" "$(decisions ok)" 20
check "edgefront: over the limit" "$(decisions over_limit)" 4
check "Envoy: OK" "$(stat cluster.app.ratelimit.ok)" 20
check "Envoy: over the limit" "$(stat cluster.app.ratelimit.over_limit)" 4
check "Envoy: errors" "$(stat cluster.app.ratelimit.error)" 0

echo
echo "5. edgefront stops: Envoy fails open, as failure_mode_deny: false asks"
kill "$rls_pid"
wait "$rls_pid" 2>/dev/null || true
rls_pid=
check "key a, already spent, is let through" "$(burst a 2 / | tr '\n' ' ')" "200 200 "
check "Envoy: allowed on failure" "$(stat cluster.app.ratelimit.failure_mode_allowed)" 2
start_rls
fresh_window
check "edgefront is back: key e limited again" "$(burst e 4 / | tr '\n' ' ')" "200 200 200 429 "

echo
if [ "$failures" -ne 0 ]; then
    echo "$failures check(s) failed"
    docker logs --tail 20 "$envoy" 2>&1 | sed 's/^/   envoy: /'
    tail -5 "$work/rls.log" | sed 's/^/   rls: /'
    exit 1
fi
echo "all checks passed"
