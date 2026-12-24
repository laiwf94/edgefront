#!/usr/bin/env bash
# Swap Redis for edgefront under an unchanged app, end to end. Each step
# prints what happened and checks it; the script exits non-zero if any
# check fails.
#
#   1. examples/redis_protocol/app.py, a small web app, limits through
#      Redis: 5 requests per 4-second window per API key with INCR and
#      EXPIRE NX in MULTI, behind Redis's password. Its login route uses
#      redis-cell's CL.THROTTLE, which a Redis without the module refuses,
#      so the app fails closed there.
#   2. Redis stops and `edgefront rls --redis` takes its port, with the
#      same password. The app keeps running: same process, same file,
#      same REDIS_URL; it reconnects on its next request.
#   3. the same requests get the same answers from edgefront, and the
#      window ends after 4 seconds as Redis's EXPIRE ended it
#   4. the login route now works: CL.THROTTLE needs no module
#   5. redis-cli sees the app's keys, a wrong password is refused, and a
#      command edgefront does not serve gets a clear error on a
#      connection that stays open
#
# Runs on Linux with redis-server and redis-cli (Debian and Ubuntu's
# redis-server package), python3 and curl. EDGEFRONT_BIN names a built
# binary to use instead of building one; crates/edgefront/tests/
# e2e_redis_protocol.rs runs the script that way. The ports are 19410 to
# 19412 unless REDIS_DEMO_PORT names the first of three others.
set -euo pipefail
cd "$(dirname "$0")/.."
if [ -z "${EDGEFRONT_BIN:-}" ]; then
    cargo build --release --locked -q -p edgefront --bin edgefront
    EDGEFRONT_BIN=target/release/edgefront
fi
for tool in redis-server redis-cli python3 curl; do
    command -v "$tool" >/dev/null || { echo "needs $tool on PATH" >&2; exit 2; }
done
work=$(mktemp -d /tmp/redisdemo.XXXXXX)
app=${REDIS_DEMO_PORT:-19410}
store=$((app + 1))
rls=$((app + 2))
password=demo-secret
failures=0
cleanup() {
    for p in ${app_pid:-} ${redis_pid:-} ${edgefront_pid:-}; do kill "$p" 2>/dev/null || true; done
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
# The status of each of $2 requests to /api with API key $1.
burst() {
    local urls=()
    for _ in $(seq "$2"); do urls+=(-o /dev/null "http://127.0.0.1:$app/api"); done
    curl -s -H "x-api-key: $1" -w '%{http_code}\n' "${urls[@]}" | tr '\n' ' '
}
# The status of each of $2 login attempts by user $1.
logins() {
    local urls=()
    for _ in $(seq "$2"); do urls+=(-o /dev/null "http://127.0.0.1:$app/login?user=$1"); done
    curl -s -X POST -w '%{http_code}\n' "${urls[@]}" | tr '\n' ' '
}
# One header of a request to /api with key $1, after the burst before it.
header() {
    curl -s -D - -o /dev/null -H "x-api-key: $1" "http://127.0.0.1:$app/api" |
        tr -d '\r' | sed -n "s/^$2: //Ip"
}
cli() { redis-cli -p "$store" --no-auth-warning "$@" 2>&1; }
wait_for_store() {
    for _ in $(seq 100); do
        [ "$(cli -a "$password" PING)" = PONG ] && return
        sleep 0.1
    done
}

echo "1. the app limits through Redis ($(redis-server --version | sed 's/.* v=\([^ ]*\).*/\1/'))"
redis-server --port "$store" --bind 127.0.0.1 --save '' --appendonly no \
    --requirepass "$password" --dir "$work" >"$work/redis.log" 2>&1 &
redis_pid=$!
wait_for_store
check "Redis answers" "$(cli -a "$password" PING)" PONG
sum=$(sha256sum examples/redis_protocol/app.py)
PORT=$app REDIS_URL="redis://:$password@127.0.0.1:$store" LIMIT=5 WINDOW=4 \
    python3 examples/redis_protocol/app.py 2>"$work/app.log" &
app_pid=$!
for _ in $(seq 100); do
    curl -s -o /dev/null "http://127.0.0.1:$app/" && break
    sleep 0.1
done
check "key a, 7 requests" "$(burst a 7)" "200 200 200 200 200 429 429 "
check "key b has its own 5" "$(burst b 6)" "200 200 200 200 200 429 "
retry=$(header a retry-after)
check "Retry-After within the 4 s window" "$((retry >= 1 && retry <= 4))" 1
check "Redis counted key a" "$(cli -a "$password" GET rl:a)" 8
check "login without redis-cell" "$(logins x 1)" "503 "
curl -s -X POST "http://127.0.0.1:$app/login?user=x" | sed 's/^/   /'

echo
echo "2. Redis stops and edgefront takes its port; the app keeps running"
cli -a "$password" SHUTDOWN NOSAVE >/dev/null || true
wait "$redis_pid" 2>/dev/null || true
redis_pid=
mkdir -p "$work/runtime/config"
printf 'domain: app\ndescriptors: []\n' >"$work/runtime/config/app.yaml"
REDIS_PASSWORD=$password RUNTIME_ROOT="$work/runtime" RUNTIME_SUBDIRECTORY= EDGEFRONT_LOG=info \
    "$EDGEFRONT_BIN" rls --listen "127.0.0.1:$rls" --redis "127.0.0.1:$store" \
    >"$work/edgefront.log" 2>&1 &
edgefront_pid=$!
wait_for_store
sed -n 's/.*"redis":"\([^"]*\)".*/   edgefront rls answers Redis clients on \1/p' "$work/edgefront.log"
check "edgefront answers" "$(cli -a "$password" PING)" PONG
check "the same app process" "$(kill -0 "$app_pid" && echo running)" running
check "the same app file" "$(sha256sum examples/redis_protocol/app.py)" "$sum"

echo
echo "3. the same requests, the same answers"
check "key a, 7 requests" "$(burst a 7)" "200 200 200 200 200 429 429 "
check "key b has its own 5" "$(burst b 6)" "200 200 200 200 200 429 "
check "RateLimit-Remaining for a new key" "$(header c ratelimit-remaining)" 4
retry=$(header a retry-after)
check "Retry-After within the 4 s window" "$((retry >= 1 && retry <= 4))" 1
check "connections the app opened, before and after" "$(grep -c 'connected to the store' "$work/app.log")" 2
sleep 5
check "key a's window has ended" "$(burst a 2)" "200 200 "

echo
echo "4. CL.THROTTLE needs no module: 3 login attempts, then one a minute"
check "user x, 5 attempts" "$(logins x 5)" "200 200 200 429 429 "
check "user y has its own" "$(logins y 1)" "200 "
# Rounded up to whole seconds, as redis-cell does.
retry=$(curl -s -D - -o /dev/null -X POST "http://127.0.0.1:$app/login?user=x" |
    tr -d '\r' | sed -n 's/^retry-after: //Ip')
check "Retry-After within the minute" "$((retry >= 59 && retry <= 60))" 1

echo
echo "5. redis-cli against edgefront"
check "GET rl:a" "$(cli -a "$password" GET rl:a)" 2
ttl=$(cli -a "$password" TTL rl:a)
check "TTL rl:a within the window" "$((ttl >= 1 && ttl <= 4))" 1
check "redis-cell's answer for user z" "$(cli -a "$password" CL.THROTTLE login:z 2 1 60 | tr '\n' ' ')" "0 3 2 -1 60 "
check "a wrong password" "$(cli AUTH wrong | cut -d' ' -f1)" WRONGPASS
check "no password" "$(cli PING | cut -d' ' -f1)" NOAUTH
session=$(printf 'EVAL "return 1" 0\nPING\n' | cli -a "$password")
echo "$session" | sed 's/^/   /'
check "EVAL is refused with a reason" "$(echo "$session" | grep -c '^ERR edgefront does not run scripts')" 1
check "and the connection still answers" "$(echo "$session" | tail -1)" PONG

echo
if [ "$failures" -ne 0 ]; then
    echo "$failures check(s) failed"
    tail -5 "$work/app.log" | sed 's/^/   app: /'
    tail -5 "$work/edgefront.log" | sed 's/^/   edgefront: /'
    exit 1
fi
echo "all checks passed"
