"""django-ratelimit, on Django's own Redis cache backend, pointed at
edgefront unchanged; then redis-py sending CL.THROTTLE and an INCR and
EXPIRE window in a MULTI, in RESP2 and RESP3. Exits non-zero, saying
what differed, when edgefront answers anything differently from Redis.
"""

import os
import sys
import time
import zlib

PORT = int(os.environ["EDGEFRONT_PORT"])
URL = f"redis://127.0.0.1:{PORT}/0"

import django
from django.conf import settings

settings.configure(
    CACHES={
        "default": {
            "BACKEND": "django.core.cache.backends.redis.RedisCache",
            "LOCATION": URL,
        }
    },
    RATELIMIT_USE_CACHE="default",
)
django.setup()

import redis
from django.http import HttpResponse
from django.test import RequestFactory
from django_ratelimit.decorators import ratelimit
from django_ratelimit.core import get_usage

CELL = [
    [0, 5, 4, -1, 60],
    [0, 5, 3, -1, 120],
    [0, 5, 2, -1, 180],
    [0, 5, 1, -1, 240],
    [0, 5, 0, -1, 300],
    [1, 5, 0, 60, 300],
]


def expect(what, got, want):
    if got != want:
        sys.exit(f"python: {what}: got {got!r}, want {want!r}")


def wait_out_window_end(value, period):
    """Sleeps past django-ratelimit's window for `value` when it ends in
    the next two seconds, so the requests below share one window."""
    ts = time.time()
    t = int(ts)
    w = t - (t % period) + (zlib.crc32(value.encode()) % period)
    if w < t:
        w += period
    if w - ts < 2:
        time.sleep(w - ts + 0.1)


@ratelimit(key="ip", rate="5/m", block=False)
def view(request):
    return HttpResponse(status=429 if request.limited else 200)


def django_ratelimit_window():
    rf = RequestFactory()
    wait_out_window_end("203.0.113.7", 60)
    codes = [view(rf.get("/", REMOTE_ADDR="203.0.113.7")).status_code for _ in range(7)]
    expect("django-ratelimit 5/m, 7 requests", codes, [200] * 5 + [429] * 2)
    # Another address has its own window.
    expect(
        "django-ratelimit, another address",
        view(rf.get("/", REMOTE_ADDR="203.0.113.8")).status_code,
        200,
    )
    usage = get_usage(
        rf.get("/", REMOTE_ADDR="203.0.113.7"),
        group="__main__.view",
        key="ip",
        rate="5/m",
        increment=False,
    )
    expect("django-ratelimit usage count", usage["count"], 7)
    expect("django-ratelimit should_limit", usage["should_limit"], True)


def client_commands(protocol):
    r = redis.Redis(host="127.0.0.1", port=PORT, protocol=protocol)
    expect("PING", r.ping(), True)
    key = f"cell:python:{protocol}"
    got = [r.execute_command("CL.THROTTLE", key, 4, 1, 60) for _ in range(6)]
    expect(f"CL.THROTTLE in RESP{protocol}", [list(a) for a in got], CELL)

    # A fixed window: INCR then EXPIRE in one MULTI.
    key = f"window:python:{protocol}"
    counts = []
    for _ in range(3):
        pipe = r.pipeline(transaction=True)
        pipe.incr(key)
        pipe.expire(key, 60, nx=True)
        counts.append(pipe.execute())
    expect("MULTI INCR, EXPIRE NX", counts, [[1, True], [2, False], [3, False]])
    ttl = r.ttl(key)
    if not 59 <= ttl <= 60:
        sys.exit(f"python: TTL after EXPIRE 60: {ttl}")
    expect("GET", r.get(key), b"3")

    # Unsupported commands are refused and the connection carries on.
    try:
        r.eval("return 1", 0)
        sys.exit("python: EVAL was answered")
    except redis.ResponseError as e:
        if "does not run scripts" not in str(e):
            sys.exit(f"python: EVAL refused with {e}")
    expect("PING after EVAL", r.ping(), True)
    r.close()


django_ratelimit_window()
client_commands(2)
client_commands(3)
print("python: django-ratelimit and redis-py ok")
