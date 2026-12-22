//! Redis clients as the clients: redis-cli and three Redis limiter
//! libraries, each in its own container, pointed at edgefront's Redis
//! front end with nothing changed but the address.
//!
//! | container | library | what it sends |
//! |---|---|---|
//! | `redis` | redis-cli | `CL.THROTTLE`, an `INCR` and `EXPIRE` window, `EVAL` refused, RESP2 and RESP3 |
//! | `python` | django-ratelimit on Django's Redis cache, redis-py | `SET NX EX` then `INCRBY`; `CL.THROTTLE` and `INCR`, `EXPIRE NX` in `MULTI` |
//! | `golang` | go-chi/httprate with httprate-redis, go-redis | `INCRBY`, `EXPIRE` in `MULTI`, `MGET`; the same through go-redis |
//! | `node` | koa2-ratelimit's Redis store, node-redis | `GET`, `TTL` in `MULTI`, `SETEX`, `INCRBY`; the same through node-redis |
//!
//! Each library limits five requests a minute and is sent seven: the
//! first five pass and the last two are limited, while a second client
//! still passes. Each client also sends redis-cell's `CL.THROTTLE` as a
//! raw command, as applications using redis-cell do, and expects the
//! module's five integers exactly; sends `EVAL`, which edgefront refuses
//! with an error naming what to use instead; and then `PING`s on the same
//! connection, so a refusal never closes it. The programs are in
//! `tests/data/resp_clients/` and exit non-zero, saying what differed,
//! when an answer is not Redis's.
//!
//! edgefront runs in this process, on an ephemeral port on loopback,
//! with the containers on the host's network. The handler records each
//! command it answers, so a test also checks that the library sent the
//! commands it is here for, and did not, say, fall back to a local
//! counter. Versions are pinned: images by digest, packages in
//! `requirements.txt`, `go.sum` and `package-lock.json`. The packages are
//! installed when a container starts; a host that reaches the registries
//! through a proxy passes it on, `HTTPS_PROXY` and `HTTP_PROXY`, with the
//! CA bundle in `SSL_CERT_FILE`.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use edgefront_limiter::service::resp::{
    self, Command as RespCommand, CommandHandler, Encoder, Limits, Session,
};
use edgefront_limiter::service::resp_cmds::{KeyspaceOptions, RedisCommands};
use tokio::net::TcpListener;
use tokio::runtime::Runtime;

const REDIS: &str =
    "redis:7.4-alpine@sha256:7f7d30b7fdd09467bac58198a1f166dd69789d348d4fe859cccb20e0cf287fbe";
const PYTHON: &str =
    "python:3.12-slim@sha256:d348349087e79cfc52b4a3eda389c62ff9cee8f71f01cafb9e0f4e3e7eb70c14";
const GOLANG: &str =
    "golang:1.26-alpine@sha256:4d2cf55d41880773be5cf6ad35fbdd53d3555d44e476a7892594482eac973bbe";
const NODE: &str =
    "node:22-alpine@sha256:83d923b3c7447fd998cbada9d918d67f64efc7375a104f4ce681f0e8cd496400";

/// How long a container may take, its package installs included.
const DEADLINE: Duration = Duration::from_secs(600);

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/resp_clients");

/// edgefront's Redis commands, recording the name of each it answers.
struct Recorder {
    cmds: RedisCommands,
    seen: Mutex<BTreeSet<String>>,
}

impl CommandHandler for Recorder {
    fn call(&self, session: &mut Session, cmd: &RespCommand<'_>, out: &mut Encoder<'_>) {
        let name = String::from_utf8_lossy(cmd.name()).to_ascii_lowercase();
        self.seen.lock().unwrap().insert(name);
        self.cmds.call(session, cmd, out);
    }

    fn check(&self, cmd: &RespCommand<'_>) -> Result<(), String> {
        self.cmds.check(cmd)
    }
}

/// edgefront's Redis front end on loopback, as a server runs it: one
/// keyspace for every connection.
struct Server {
    rt: Runtime,
    port: u16,
    handler: Arc<Recorder>,
}

impl Server {
    fn start() -> Server {
        let rt = Runtime::new().unwrap();
        let handler = Arc::new(Recorder {
            cmds: RedisCommands::new(&KeyspaceOptions::default()),
            seen: Mutex::new(BTreeSet::new()),
        });
        let listener = rt.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let h = handler.clone();
        rt.spawn(async move {
            let ids = AtomicU64::new(1);
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                stream.set_nodelay(true).unwrap();
                let id = ids.fetch_add(1, Ordering::Relaxed);
                let h = h.clone();
                tokio::spawn(async move {
                    let mut session = Session::new(id, None);
                    let _ = resp::serve(stream, &mut session, &*h, &Limits::default()).await;
                });
            }
        });
        Server { rt, port, handler }
    }

    /// Checks that every command in `wanted` reached the handler.
    fn assert_seen(&self, wanted: &[&str]) {
        let seen = self.handler.seen.lock().unwrap();
        let missing: Vec<_> = wanted.iter().filter(|c| !seen.contains(**c)).collect();
        assert!(missing.is_empty(), "never sent {missing:?}; sent {seen:?}");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // The accept loop never ends on its own.
        let rt = std::mem::replace(&mut self.rt, Runtime::new().unwrap());
        rt.shutdown_background();
    }
}

/// Runs `cmd` in `image` on the host's network with `port` as
/// `EDGEFRONT_PORT`, the client program's directory `dir` (if any)
/// mounted read-only at `/src`, and `stdin` written to it, returning what
/// it printed. Panics, with its output, when it fails or overruns
/// [`DEADLINE`].
fn run(image: &str, port: u16, dir: Option<&str>, cmd: &[&str], stdin: &str) -> String {
    let name = format!(
        "edgefront-resp-clients-{}-{}",
        std::process::id(),
        image.split(':').next().unwrap()
    );
    let mut args: Vec<String> = ["run", "--rm", "-i", "--network", "host", "--name", &name]
        .map(String::from)
        .to_vec();
    args.extend(["-e".into(), format!("EDGEFRONT_PORT={port}")]);
    for var in ["HTTPS_PROXY", "HTTP_PROXY", "https_proxy", "http_proxy"] {
        if std::env::var_os(var).is_some() {
            args.extend(["-e".into(), var.into()]);
        }
    }
    if let Some(ca) = std::env::var_os("SSL_CERT_FILE").filter(|p| Path::new(p).is_file()) {
        const AT: &str = "/etc/ssl/edgefront-ca.pem";
        args.extend([
            "-v".into(),
            format!("{}:{AT}:ro", ca.to_string_lossy()),
            "-e".into(),
            format!("SSL_CERT_FILE={AT}"),
            "-e".into(),
            format!("PIP_CERT={AT}"),
            "-e".into(),
            format!("NODE_EXTRA_CA_CERTS={AT}"),
        ]);
    }
    if let Some(dir) = dir {
        args.extend(["-v".into(), format!("{DATA}/{dir}:/src:ro")]);
    }
    args.push(image.into());
    args.extend(cmd.iter().map(|s| s.to_string()));

    let mut child = Command::new("docker")
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("docker: {e}; the Redis client tests need Docker"));
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let drain = |mut r: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut s = String::new();
            r.read_to_string(&mut s).unwrap();
            s
        })
    };
    let out = drain(Box::new(child.stdout.take().unwrap()));
    let err = drain(Box::new(child.stderr.take().unwrap()));
    let start = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if start.elapsed() > DEADLINE {
            let _ = Command::new("docker").args(["rm", "-f", &name]).output();
            let _ = child.kill();
            let _ = child.wait();
            panic!(
                "{image} {cmd:?} still running after {DEADLINE:?}: {}{}",
                out.join().unwrap(),
                err.join().unwrap()
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let (out, err) = (out.join().unwrap(), err.join().unwrap());
    assert!(
        status.success(),
        "{image} {cmd:?}: {status}\n--- stdout\n{out}--- stderr\n{err}"
    );
    out
}

/// One `redis-cli` session, its commands on stdin, so they share one
/// connection: `-3` for RESP3.
fn redis_cli(port: u16, resp3: bool, commands: &str) -> String {
    let port = port.to_string();
    let mut cmd = vec!["redis-cli", "-p", &port];
    if resp3 {
        cmd.push("-3");
    }
    run(REDIS, port.parse().unwrap(), None, &cmd, commands)
}

/// redis-cell's answers to `CL.THROTTLE key 4 1 60` six times on a fresh
/// key, one integer a line as redis-cli prints them.
const CELL: &str = "0\n5\n4\n-1\n60\n\
                    0\n5\n3\n-1\n120\n\
                    0\n5\n2\n-1\n180\n\
                    0\n5\n1\n-1\n240\n\
                    0\n5\n0\n-1\n300\n\
                    1\n5\n0\n60\n300\n";

#[test]
fn redis_cli_throttles_counts_windows_and_keeps_the_connection() {
    let server = Server::start();
    for resp3 in [false, true] {
        let key = if resp3 { "cli3" } else { "cli2" };
        let session = format!(
            "PING\n\
             {cell}\
             INCR window:{key}\n\
             EXPIRE window:{key} 60 NX\n\
             INCR window:{key}\n\
             EXPIRE window:{key} 60 NX\n\
             TTL window:{key}\n\
             SET open:{key} 0 EX 60 NX\n\
             SET open:{key} 0 EX 60 NX\n\
             INCRBY open:{key} 3\n\
             MGET window:{key} open:{key} missing\n\
             EVAL \"return 1\" 0\n\
             ZADD z 1 a\n\
             NOSUCH x\n\
             PING\n",
            cell = format!("CL.THROTTLE cell:{key} 4 1 60\n").repeat(6),
        );
        let out = redis_cli(server.port, resp3, &session);
        // redis-cli prints a null as an empty line, and an empty line
        // after an error.
        let want = format!(
            "PONG\n\
             {CELL}\
             1\n1\n2\n0\n60\n\
             OK\n\n3\n\
             2\n3\n\n\
             ERR edgefront does not run scripts: limit with CL.THROTTLE, or INCR and EXPIRE (in MULTI if they must go together)\n\n\
             ERR edgefront does not serve sorted sets: use CL.THROTTLE for a smooth limit, or INCR and EXPIRE for a fixed window\n\n\
             ERR unknown command 'NOSUCH', with args beginning with: 'x' \n\n\
             PONG\n"
        );
        assert_eq!(out, want, "redis-cli in RESP{}", if resp3 { 3 } else { 2 });
    }
    // redis-cli -3 says HELLO 3 and prints the server's description, a
    // map, a key and its value a line; this is the third connection.
    assert_eq!(
        redis_cli(server.port, true, "HELLO 3\n"),
        "server edgefront\nversion 7.2.0\nproto 3\nid 3\nmode standalone\nrole master\nmodules \n"
    );
    server.assert_seen(&[
        "cl.throttle",
        "incr",
        "expire",
        "ttl",
        "set",
        "incrby",
        "mget",
        "eval",
        "zadd",
        "ping",
    ]);
}

#[test]
fn django_ratelimit_and_redis_py() {
    let server = Server::start();
    let out = run(
        PYTHON,
        server.port,
        Some("python"),
        &[
            "sh",
            "-ec",
            "pip install --quiet --no-cache-dir --disable-pip-version-check \
             --root-user-action=ignore -r /src/requirements.txt\n\
             python /src/client.py",
        ],
        "",
    );
    assert!(
        out.contains("python: django-ratelimit and redis-py ok"),
        "{out}"
    );
    // Django's cache opens a window with SET NX EX and counts with
    // INCRBY (redis-py sends its INCR as INCRBY too); redis-py sends the
    // rest.
    server.assert_seen(&[
        "set",
        "exists",
        "incrby",
        "get",
        "cl.throttle",
        "expire",
        "ttl",
        "eval",
    ]);
}

#[test]
fn httprate_redis_and_go_redis() {
    let server = Server::start();
    let out = run(
        GOLANG,
        server.port,
        Some("go"),
        &[
            "sh",
            "-ec",
            "cp -R /src /tmp/app\n\
             cd /tmp/app\n\
             GOTOOLCHAIN=local GOFLAGS=-mod=readonly go run .",
        ],
        "",
    );
    assert!(out.contains("go: httprate-redis and go-redis ok"), "{out}");
    // httprate-redis counts with INCRBY and EXPIRE in MULTI and reads the
    // current and previous windows with MGET.
    server.assert_seen(&[
        "incrby",
        "expire",
        "mget",
        "cl.throttle",
        "incr",
        "ttl",
        "eval",
    ]);
}

#[test]
fn koa2_ratelimit_and_node_redis() {
    let server = Server::start();
    let out = run(
        NODE,
        server.port,
        Some("node"),
        &[
            "sh",
            "-ec",
            "cp -R /src /tmp/app\n\
             cd /tmp/app\n\
             npm ci --silent --no-audit --no-fund\n\
             node client.js",
        ],
        "",
    );
    assert!(
        out.contains("node: koa2-ratelimit and node-redis ok"),
        "{out}"
    );
    // koa2-ratelimit reads a window with GET and TTL in MULTI, opens it
    // with SETEX and counts with INCRBY.
    server.assert_seen(&[
        "get",
        "ttl",
        "setex",
        "incrby",
        "cl.throttle",
        "incr",
        "expire",
        "mget",
        "eval",
    ]);
}
