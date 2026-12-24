#!/usr/bin/env python3
"""A small web app that rate limits through Redis, as many apps do.

It knows nothing about edgefront: it speaks the Redis protocol (RESP2) to
whatever answers at REDIS_URL, and examples/redis_protocol.sh swaps the
Redis there for edgefront while this process keeps running.

    GET  /api            X-Api-Key: <key>   LIMIT requests per WINDOW seconds
                                            per key, a fixed window counted
                                            with INCR and EXPIRE NX in MULTI
    POST /login?user=<u>                    redis-cell's CL.THROTTLE: a burst
                                            of 3, then one a minute per user

An over-limit request is 429 with Retry-After. When the store cannot be
reached or answers an error the app fails closed: 503 with the error.

Environment: PORT, REDIS_URL (redis://[:password@]host:port, default
redis://127.0.0.1:6379), LIMIT (default 5) and WINDOW (default 60).
Python's standard library only.
"""

import os
import socket
import sys
import urllib.parse
from http.server import BaseHTTPRequestHandler, HTTPServer


class StoreError(Exception):
    """An error answer from the store, or no store to answer."""


class Redis:
    """A minimal RESP2 client: one connection, opened again when it fails."""

    def __init__(self, url):
        u = urllib.parse.urlsplit(url)
        if u.scheme != "redis":
            raise ValueError(f"REDIS_URL {url!r} is not redis://")
        self.addr = (u.hostname or "127.0.0.1", u.port or 6379)
        self.password = urllib.parse.unquote(u.password) if u.password else None
        self.sock = None
        self.buf = b""
        self.connections = 0

    def _connect(self):
        self.sock = socket.create_connection(self.addr, timeout=2)
        self.buf = b""
        self.connections += 1
        print(f"app: connected to the store at {self.addr[0]}:{self.addr[1]}"
              f" (connection {self.connections})", file=sys.stderr, flush=True)
        if self.password is not None:
            self._send([["AUTH", self.password]])
            reply = self._read()
            if isinstance(reply, StoreError):
                raise reply

    def _close(self):
        if self.sock is not None:
            self.sock.close()
        self.sock = None

    def _send(self, commands):
        out = bytearray()
        for args in commands:
            out += b"*%d\r\n" % len(args)
            for a in args:
                a = str(a).encode()
                out += b"$%d\r\n%s\r\n" % (len(a), a)
        self.sock.sendall(out)

    def _line(self):
        while b"\r\n" not in self.buf:
            chunk = self.sock.recv(4096)
            if not chunk:
                raise ConnectionError("the store closed the connection")
            self.buf += chunk
        line, self.buf = self.buf.split(b"\r\n", 1)
        return line

    def _read(self):
        line = self._line()
        kind, rest = line[:1], line[1:]
        if kind == b"+":
            return rest.decode()
        if kind == b"-":
            return StoreError(rest.decode())
        if kind == b":":
            return int(rest)
        if kind == b"$":
            n = int(rest)
            if n < 0:
                return None
            while len(self.buf) < n + 2:
                chunk = self.sock.recv(4096)
                if not chunk:
                    raise ConnectionError("the store closed the connection")
                self.buf += chunk
            data, self.buf = self.buf[:n], self.buf[n + 2:]
            return data.decode()
        if kind == b"*":
            n = int(rest)
            return None if n < 0 else [self._read() for _ in range(n)]
        raise ConnectionError(f"not RESP: {line[:40]!r}")

    def pipeline(self, commands):
        """Sends commands together and returns their answers in order. A
        connection that has failed is opened again once, so the store can
        restart, or be replaced, under a running app."""
        for attempt in (1, 2):
            try:
                if self.sock is None:
                    self._connect()
                self._send(commands)
                return [self._read() for _ in commands]
            except (OSError, ConnectionError) as e:
                self._close()
                if attempt == 2:
                    raise StoreError(f"store unavailable: {e}") from e
        raise AssertionError("unreachable")

    def call(self, *args):
        reply = self.pipeline([list(args)])[0]
        if isinstance(reply, StoreError):
            raise reply
        return reply


LIMIT = int(os.environ.get("LIMIT", "5"))
WINDOW = int(os.environ.get("WINDOW", "60"))
store = Redis(os.environ.get("REDIS_URL", "redis://127.0.0.1:6379"))


def fixed_window(key):
    """(allowed, remaining, retry_after): counts the request in key's
    window, which starts at its first request and lasts WINDOW seconds."""
    k = f"rl:{key}"
    replies = store.pipeline([["MULTI"], ["INCR", k], ["EXPIRE", k, WINDOW, "NX"],
                              ["TTL", k], ["EXEC"]])
    for r in replies:
        if isinstance(r, StoreError):
            raise r
    count, _, ttl = replies[-1]
    for r in (count, ttl):
        if isinstance(r, StoreError):
            raise r
    return count <= LIMIT, max(LIMIT - count, 0), max(ttl, 1)


def throttle(user):
    """(allowed, remaining, retry_after) from redis-cell's CL.THROTTLE: a
    burst of 3 attempts, then one a minute."""
    limited, _, remaining, retry_after, _ = store.call(
        "CL.THROTTLE", f"login:{user}", 2, 1, 60)
    return limited == 0, remaining, retry_after


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def _answer(self, status, body, headers=()):
        body = (body + "\n").encode()
        self.send_response(status)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        for name, value in headers:
            self.send_header(name, str(value))
        self.end_headers()
        self.wfile.write(body)

    def _limited(self, decide, key, limit):
        try:
            allowed, remaining, retry_after = decide(key)
        except StoreError as e:
            self._answer(503, f"limiter error: {e}")
            return
        headers = [("RateLimit-Limit", limit), ("RateLimit-Remaining", remaining)]
        if allowed:
            self._answer(200, "ok", headers)
        else:
            self._answer(429, "too many requests", headers + [("Retry-After", retry_after)])

    def do_GET(self):
        if self.path != "/api":
            self._answer(404, "not found")
            return
        self._limited(fixed_window, self.headers.get("X-Api-Key", "anonymous"), LIMIT)

    def do_POST(self):
        u = urllib.parse.urlsplit(self.path)
        if u.path != "/login":
            self._answer(404, "not found")
            return
        user = urllib.parse.parse_qs(u.query).get("user", ["anonymous"])[0]
        self._limited(throttle, user, 3)

    def log_message(self, format, *args):
        pass


if __name__ == "__main__":
    port = int(os.environ.get("PORT", "8080"))
    print(f"app: listening on 127.0.0.1:{port}", file=sys.stderr, flush=True)
    HTTPServer(("127.0.0.1", port), Handler).serve_forever()
