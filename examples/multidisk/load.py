#!/usr/bin/env python3
"""HTTP load for examples/multidisk.sh, standard library only.

Object i is /static/obj-<i>?size=<n>, n from 512 to 4,096 bytes, the same
on every run.

  load.py fill ADDR COUNT THREADS     every object once; prints counts
  load.py load ADDR COUNT THREADS DIR random objects until DIR/stop exists;
                                      writes DIR/load.json

Counts are kept per phase, the word in DIR/phase when the response came
back: answers by status and by cache outcome (hit or miss, from
Cache-Status), and requests that found no listener ("refused").
"""

import http.client
import json
import os
import random
import sys
import threading
import time
from collections import Counter, defaultdict


def size_of(i):
    return 512 + (i * 7919) % 3585


def path_of(i):
    return f"/static/obj-{i}?size={size_of(i)}"


class Client:
    """One keep-alive connection, opened again after any failure."""

    def __init__(self, addr):
        host, port = addr.rsplit(":", 1)
        self.host, self.port = host, int(port)
        self.conn = None

    def get(self, path):
        """(status, outcome), or None when no answer came."""
        try:
            if self.conn is None:
                self.conn = http.client.HTTPConnection(self.host, self.port, timeout=5)
            self.conn.request("GET", path, headers={"Host": "multidisk.example"})
            resp = self.conn.getresponse()
            body = resp.read()
            status = resp.status
            cache = resp.getheader("cache-status", "")
            if status == 200 and len(body) != int(path.rsplit("=", 1)[1]):
                return (0, "short body")
            return (status, "hit" if "; hit" in cache else "miss")
        except (OSError, http.client.HTTPException):
            if self.conn is not None:
                self.conn.close()
            self.conn = None
            return None


def fill(addr, count, threads):
    totals = Counter()
    lock = threading.Lock()
    next_i = iter(range(1, count + 1))

    def worker():
        client = Client(addr)
        mine = Counter()
        while True:
            with lock:
                i = next(next_i, None)
            if i is None:
                break
            got = client.get(path_of(i))
            mine["refused" if got is None else str(got[0])] += 1
            if got is not None:
                mine[got[1]] += 1
        with lock:
            totals.update(mine)

    started = time.monotonic()
    workers = [threading.Thread(target=worker) for _ in range(threads)]
    for w in workers:
        w.start()
    for w in workers:
        w.join()
    totals["seconds"] = round(time.monotonic() - started, 2)
    print(json.dumps(totals, sort_keys=True))


def load(addr, count, threads, work):
    phase_file = os.path.join(work, "phase")
    stop_file = os.path.join(work, "stop")
    state = {"phase": "start", "stop": False}
    counts = defaultdict(Counter)
    lock = threading.Lock()

    def watch():
        while not os.path.exists(stop_file):
            try:
                with open(phase_file) as f:
                    state["phase"] = f.read().strip() or state["phase"]
            except OSError:
                pass
            time.sleep(0.01)
        state["stop"] = True

    def worker(seed):
        rng = random.Random(seed)
        client = Client(addr)
        mine = defaultdict(Counter)
        while not state["stop"]:
            got = client.get(path_of(rng.randint(1, count)))
            phase = state["phase"]
            if got is None:
                mine[phase]["refused"] += 1
                time.sleep(0.01)
            else:
                mine[phase][str(got[0])] += 1
                mine[phase][got[1]] += 1
        with lock:
            for phase, c in mine.items():
                counts[phase].update(c)

    watcher = threading.Thread(target=watch)
    watcher.start()
    workers = [threading.Thread(target=worker, args=(n,)) for n in range(threads)]
    for w in workers:
        w.start()
    for w in workers:
        w.join()
    watcher.join()
    with open(os.path.join(work, "load.json.tmp"), "w") as f:
        json.dump(counts, f, sort_keys=True)
    os.rename(os.path.join(work, "load.json.tmp"), os.path.join(work, "load.json"))


def main(argv):
    if len(argv) == 5 and argv[1] == "fill":
        fill(argv[2], int(argv[3]), int(argv[4]))
    elif len(argv) == 6 and argv[1] == "load":
        load(argv[2], int(argv[3]), int(argv[4]), argv[5])
    else:
        sys.exit(__doc__)


if __name__ == "__main__":
    main(sys.argv)
