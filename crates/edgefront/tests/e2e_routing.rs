//! End to end: a canary rollout from 1% to 50% on `edgefront proxy`, with
//! the route's traffic mirrored to a slow shadow cluster.
//!
//! The binary serves `shop.example` from a config file with three routes:
//! `/checkout/` with an `x-canary: force` header goes to `canary` (testers
//! opting in), the rest of `/checkout/` is a weighted split of `stable`
//! (two endpoints) and `canary` (listed last) with a cohort on the
//! `session` cookie, mirrored at 10% to `shadow`, and `/static/` goes to
//! `stable` with no mirror. The shadow reads each copy, then waits a second
//! before answering 500, four times the mirror's 250 ms timeout. Each copy
//! keeps its connection for that late answer, so the mirror is given
//! enough connections (`max_connections`) to send every sampled copy.
//!
//! 20,000 users, each with their own `session` cookie, send one request at
//! every stage of the rollout (1%, 5%, 10%, 25% and 50%): 100,000 requests
//! on the split over eight kept-alive connections, one in fifty a POST with
//! a body. Between stages the file is rewritten and `POST /reload` moves
//! the canary's weight. At every stage the test checks:
//!
//! - the canary's share of users is within 1 percentage point of its
//!   weight, and every user who was in the canary is still in it (the split
//!   only moves clients into the cluster listed last);
//! - a tenth of the users ask again and land where they did;
//! - requests with the opt-in header, and the static route, never reach the
//!   split;
//! - no client ever sees the shadow's 500 or its body, and the requests that
//!   were mirrored answered as fast as the rest: a p99 under 100 ms, where a
//!   copy that held up its primary would take the mirror's full timeout.
//!
//! Over the whole rollout about 10% of the split's requests reach the
//! shadow, each with the `-shadow` host, the user's cookie, the same path
//! and query, and a POST's whole body; none from the opt-in or static
//! routes. The proxy's `steer_requests_total` counts each cluster's answers
//! exactly as the clients saw them, and its config version counts the
//! reloads.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const EDGEFRONT: &str = env!("CARGO_BIN_EXE_edgefront");
const TIMEOUT: Duration = Duration::from_secs(10);
const TOKEN: &str = "a-rollout-admin-token-of-32-chars";

const USERS: usize = 20_000;
/// The canary's weight in millionths at each stage.
const STAGES: [u32; 5] = [10_000, 50_000, 100_000, 250_000, 500_000];
const CLIENTS: usize = 8;
/// The mirror's sample, in millionths.
const MIRROR_SAMPLE: u32 = 100_000;
/// The mirror's timeout and how long the shadow takes to answer.
const MIRROR_TIMEOUT: Duration = Duration::from_millis(250);
const SHADOW_DELAY: Duration = Duration::from_secs(1);
/// The p99 every group of requests must stay under.
const P99_LIMIT: Duration = Duration::from_millis(100);

// ---------------------------------------------------------------------------
// The origins.

/// What a server read of one request.
#[derive(Debug, Clone)]
struct Seen {
    method: String,
    target: String,
    host: String,
    cookie: String,
    body: Vec<u8>,
}

/// Reads one request from `r`, or `None` when the connection ends.
fn read_request(r: &mut BufReader<TcpStream>) -> Option<Seen> {
    let mut line = String::new();
    if r.read_line(&mut line).ok()? == 0 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next()?.to_owned();
    let target = parts.next()?.to_owned();
    let (mut host, mut cookie, mut length) = (String::new(), String::new(), 0usize);
    loop {
        line.clear();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':')?;
        let value = value.trim();
        match name.to_ascii_lowercase().as_str() {
            "host" => host = value.to_owned(),
            "cookie" => cookie = value.to_owned(),
            "content-length" => length = value.parse().ok()?,
            _ => {}
        }
    }
    let mut body = vec![0; length];
    r.read_exact(&mut body).ok()?;
    Some(Seen {
        method,
        target,
        host,
        cookie,
        body,
    })
}

/// Serves connections on a loopback port, one thread each, answering every
/// request with `respond`. Returns the address.
fn origin(respond: impl Fn(Seen) -> Vec<u8> + Send + Sync + 'static) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let respond = Arc::new(respond);
    thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(conn) = conn else { return };
            let respond = Arc::clone(&respond);
            thread::spawn(move || {
                let mut w = conn.try_clone().unwrap();
                let mut r = BufReader::new(conn);
                while let Some(seen) = read_request(&mut r) {
                    if w.write_all(&respond(seen)).is_err() {
                        return;
                    }
                }
            });
        }
    });
    addr
}

/// A live endpoint answering 200 with its cluster's name, counting what it
/// answered.
fn live(name: &'static str, count: Arc<AtomicU64>) -> String {
    origin(move |_| {
        count.fetch_add(1, Ordering::Relaxed);
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{name}",
            name.len()
        )
        .into_bytes()
    })
}

/// The shadow: records every copy as soon as it is read, then answers 500
/// after [`SHADOW_DELAY`].
fn shadow(copies: Arc<Mutex<Vec<Seen>>>) -> String {
    origin(move |seen| {
        copies.lock().unwrap().push(seen);
        thread::sleep(SHADOW_DELAY);
        b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 15\r\n\r\nfrom the shadow".to_vec()
    })
}

// ---------------------------------------------------------------------------
// The proxy.

fn config(admin: &str, stable: &[String], canary: &str, shadow: &str, weight: u32) -> String {
    let endpoints = |addrs: &[&str]| {
        addrs
            .iter()
            .map(|a| format!(r#"{{"address":"{a}"}}"#))
            .collect::<Vec<_>>()
            .join(",")
    };
    let stable: Vec<&str> = stable.iter().map(String::as_str).collect();
    format!(
        r#"{{"listen":"127.0.0.1:0","admin_listen":"{admin}",
  "routes":[
    {{"host":"shop.example","path_prefix":"/checkout/",
      "headers":[{{"name":"x-canary","exact":"force"}}],"cluster":"canary"}},
    {{"host":"shop.example","path_prefix":"/checkout/",
      "weighted_clusters":{{"clusters":[{{"name":"stable","weight":{}}},{{"name":"canary","weight":{weight}}}],
                            "cohort":{{"cookie":"session"}},"salt":"checkout-v2"}},
      "mirror":{{"cluster":"shadow","sample_per_million":{MIRROR_SAMPLE},"timeout":"{}ms","max_in_flight":4096,"max_connections":4096}}}},
    {{"host":"shop.example","path_prefix":"/static/","cluster":"stable"}}
  ],
  "clusters":[
    {{"name":"stable","endpoints":[{}]}},
    {{"name":"canary","endpoints":[{}]}},
    {{"name":"shadow","endpoints":[{}]}}
  ]}}"#,
        1_000_000 - weight,
        MIRROR_TIMEOUT.as_millis(),
        endpoints(&stable),
        endpoints(&[canary]),
        endpoints(&[shadow]),
    )
}

/// A running `edgefront proxy`, stopped with SIGTERM when dropped so it
/// writes its coverage profile under `make cov`, and killed if it does not
/// stop.
struct Proc {
    child: Child,
    proxy: String,
    admin: String,
}

impl Drop for Proc {
    fn drop(&mut self) {
        if let Ok(None) = self.child.try_wait() {
            let _ = Command::new("kill")
                .args(["-TERM", &self.child.id().to_string()])
                .status();
            let deadline = Instant::now() + TIMEOUT;
            while Instant::now() < deadline {
                if let Ok(Some(_)) = self.child.try_wait() {
                    return;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn field(line: &str, name: &str) -> String {
    let key = format!("\"{name}\":\"");
    let at = line
        .find(&key)
        .unwrap_or_else(|| panic!("{name} in {line}"))
        + key.len();
    line[at..].split('"').next().unwrap().to_owned()
}

fn start(config: &Path) -> Proc {
    let mut child = Command::new(EDGEFRONT)
        .args(["proxy", "--config"])
        .arg(config)
        .env("EDGEFRONT_ADMIN_TOKEN", TOKEN)
        .env("EDGEFRONT_DRAIN_PERIOD", "0s")
        .env("EDGEFRONT_LOG", "info")
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("start the proxy");
    let stdout = child.stdout.take().unwrap();
    let (tx, lines) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            // Keep reading after the start so the proxy's logs never block
            // on a full pipe.
            let _ = tx.send(line);
        }
    });
    let mut proc = Proc {
        child,
        proxy: String::new(),
        admin: String::new(),
    };
    let deadline = Instant::now() + TIMEOUT;
    let line = loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match lines.recv_timeout(left) {
            Ok(line) if line.contains("\"listening\"") => break line,
            Ok(_) => {}
            Err(_) => panic!("the proxy did not start listening"),
        }
    };
    proc.proxy = field(&line, "proxy");
    proc.admin = field(&line, "admin");
    proc
}

/// One admin exchange on its own connection: the status and the body.
fn admin(p: &Proc, method: &str, path: &str) -> (u16, String) {
    let mut conn = TcpStream::connect(&p.admin).unwrap();
    conn.set_read_timeout(Some(TIMEOUT)).unwrap();
    write!(
        conn,
        "{method} {path} HTTP/1.1\r\nHost: admin\r\nAuthorization: Bearer {TOKEN}\r\n\
         Content-Length: 0\r\nConnection: close\r\n\r\n"
    )
    .unwrap();
    let mut out = Vec::new();
    conn.read_to_end(&mut out).unwrap();
    let text = String::from_utf8_lossy(&out).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head.get(9..12).and_then(|s| s.parse().ok()).unwrap_or(0);
    (status, body.to_owned())
}

fn metric(p: &Proc, series: &str) -> u64 {
    let (status, body) = admin(p, "GET", "/metrics");
    assert_eq!(status, 200, "{body}");
    body.lines()
        .find_map(|l| l.strip_prefix(series)?.strip_prefix(' ')?.parse().ok())
        .unwrap_or(0)
}

// ---------------------------------------------------------------------------
// The clients.

/// One request a client sends.
#[derive(Clone)]
struct Ask {
    user: Option<usize>,
    post: bool,
    path: String,
    force: bool,
}

/// What came back: the status, the body and how long it took.
struct Answer {
    status: u16,
    body: String,
    took: Duration,
}

fn exchange(conn: &mut BufReader<TcpStream>, ask: &Ask) -> Answer {
    let mut req = format!(
        "{} {} HTTP/1.1\r\nHost: shop.example\r\n",
        if ask.post { "POST" } else { "GET" },
        ask.path
    );
    if let Some(u) = ask.user {
        req.push_str(&format!("Cookie: theme=dark; session=user-{u}\r\n"));
    }
    if ask.force {
        req.push_str("X-Canary: force\r\n");
    }
    let body = ask
        .user
        .filter(|_| ask.post)
        .map(|u| format!("{{\"user\":{u}}}"));
    let body = body.unwrap_or_default();
    req.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    let started = Instant::now();
    conn.get_mut().write_all(req.as_bytes()).expect("a request");
    let mut line = String::new();
    conn.read_line(&mut line).expect("a status line");
    let status = line
        .split(' ')
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(|| panic!("a status line, got {line:?}"));
    let mut length = 0;
    loop {
        line.clear();
        conn.read_line(&mut line).expect("a header");
        if line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    conn.read_exact(&mut body).expect("a body");
    Answer {
        status,
        body: String::from_utf8(body).unwrap(),
        took: started.elapsed(),
    }
}

/// Sends `asks` over [`CLIENTS`] kept-alive connections and returns the
/// answers in the same order.
fn send_all(proxy: &str, asks: &[Ask]) -> Vec<Answer> {
    let chunk = asks.len().div_ceil(CLIENTS);
    thread::scope(|s| {
        let workers: Vec<_> = asks
            .chunks(chunk)
            .map(|part| {
                s.spawn(move || {
                    let conn = TcpStream::connect(proxy).unwrap();
                    conn.set_read_timeout(Some(TIMEOUT)).unwrap();
                    conn.set_nodelay(true).unwrap();
                    let mut conn = BufReader::new(conn);
                    part.iter()
                        .map(|a| exchange(&mut conn, a))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap())
            .collect()
    })
}

fn p99(mut took: Vec<Duration>) -> Duration {
    assert!(!took.is_empty());
    took.sort_unstable();
    took[(took.len() * 99).div_ceil(100) - 1]
}

// ---------------------------------------------------------------------------
// The rollout.

#[test]
fn a_canary_rolls_out_from_1_to_50_percent_under_a_slow_mirror() {
    let counts: HashMap<&str, Arc<AtomicU64>> = ["stable", "canary"]
        .into_iter()
        .map(|n| (n, Arc::new(AtomicU64::new(0))))
        .collect();
    let stable = vec![
        live("stable", Arc::clone(&counts["stable"])),
        live("stable", Arc::clone(&counts["stable"])),
    ];
    let canary = live("canary", Arc::clone(&counts["canary"]));
    let copies = Arc::new(Mutex::new(Vec::new()));
    let shadow = shadow(Arc::clone(&copies));

    let dir = std::env::temp_dir().join(format!("e2e-routing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file: PathBuf = dir.join("proxy.json");
    let write = |weight: u32| {
        let text = config("127.0.0.1:0", &stable, &canary, &shadow, weight);
        std::fs::write(&file, text).unwrap();
    };
    write(STAGES[0]);
    let p = start(&file);

    // Which cluster each user was in at the last stage.
    let mut cohort: Vec<Option<&str>> = vec![None; USERS];
    // The request each mirrored copy came from: its target and body.
    let mut sent: HashMap<String, (usize, Vec<u8>)> = HashMap::new();
    let mut split_requests = 0u64;
    let mut forced_requests = 0u64;
    let mut static_requests = 0u64;
    let mut answered: HashMap<String, u64> = HashMap::new();
    let mut latencies: Vec<(String, Duration)> = Vec::new();

    for (stage, &weight) in STAGES.iter().enumerate() {
        if stage > 0 {
            write(weight);
            let (status, body) = admin(&p, "POST", "/reload");
            assert_eq!(status, 200, "{body}");
            let reply: serde_json::Value =
                serde_json::from_str(&body).unwrap_or_else(|e| panic!("{e}: {body}"));
            assert_eq!(reply["config_version"], stage + 1, "{body}");
        }

        // Every user once, then a tenth of them again, with some opt-in and
        // static requests among them.
        let mut asks = Vec::with_capacity(USERS + USERS / 10 + 400);
        for u in 0..USERS {
            asks.push(Ask {
                user: Some(u),
                post: u % 50 == 0,
                path: format!("/checkout/cart?stage={stage}&user={u}&n=0"),
                force: false,
            });
            if u % 100 == 7 {
                asks.push(Ask {
                    user: Some(u),
                    post: false,
                    path: format!("/checkout/cart?stage={stage}&user={u}&forced"),
                    force: true,
                });
                asks.push(Ask {
                    user: Some(u),
                    post: false,
                    path: format!("/static/app.js?stage={stage}&user={u}"),
                    force: false,
                });
            }
        }
        for u in (0..USERS).step_by(10) {
            asks.push(Ask {
                user: Some(u),
                post: false,
                path: format!("/checkout/cart?stage={stage}&user={u}&n=1"),
                force: false,
            });
        }
        let started = Instant::now();
        let answers = send_all(&p.proxy, &asks);
        let elapsed = started.elapsed();

        let mut now: Vec<Option<&str>> = vec![None; USERS];
        for (ask, a) in asks.iter().zip(&answers) {
            assert_eq!(
                a.status, 200,
                "{} answered {}: {}",
                ask.path, a.status, a.body
            );
            let cluster = match a.body.as_str() {
                "stable" => "stable",
                "canary" => "canary",
                other => panic!("{} answered {other:?}", ask.path),
            };
            *answered.entry(cluster.to_owned()).or_default() += 1;
            let u = ask.user.unwrap();
            if ask.force {
                assert_eq!(cluster, "canary", "{}", ask.path);
                forced_requests += 1;
            } else if ask.path.starts_with("/static/") {
                assert_eq!(cluster, "stable", "{}", ask.path);
                static_requests += 1;
            } else {
                split_requests += 1;
                match now[u] {
                    None => now[u] = Some(cluster),
                    Some(first) => {
                        assert_eq!(cluster, first, "user {u} moved within stage {stage}")
                    }
                }
                let body = if ask.post {
                    format!("{{\"user\":{u}}}").into_bytes()
                } else {
                    Vec::new()
                };
                sent.insert(ask.path.clone(), (u, body));
                latencies.push((ask.path.clone(), a.took));
            }
        }
        let in_canary = now.iter().filter(|c| **c == Some("canary")).count();
        for (u, (was, is)) in cohort.iter().zip(&now).enumerate() {
            if *was == Some("canary") {
                assert_eq!(
                    *is,
                    Some("canary"),
                    "user {u} left the canary at stage {stage}"
                );
            }
        }
        let share = in_canary as f64 / USERS as f64;
        let want = f64::from(weight) / 1e6;
        eprintln!(
            "stage {stage}: canary weight {:.1}%, {in_canary} of {USERS} users ({:.2}%), \
             {} requests in {elapsed:.2?}",
            want * 100.0,
            share * 100.0,
            asks.len()
        );
        assert!(
            (share - want).abs() <= 0.01,
            "stage {stage}: {:.2}% of users in a {:.1}% canary",
            share * 100.0,
            want * 100.0
        );
        cohort = now;
    }

    // Every copy is still running or has timed out within the mirror's
    // timeout of its request; wait that out, then for the count to settle.
    let mut last = usize::MAX;
    let deadline = Instant::now() + TIMEOUT;
    loop {
        thread::sleep(MIRROR_TIMEOUT * 2);
        let n = copies.lock().unwrap().len();
        if n == last {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "the shadow kept receiving copies"
        );
        last = n;
    }

    // About a tenth of the split's requests reached the shadow, each a whole
    // copy of a request the split served.
    let copies = copies.lock().unwrap().clone();
    let expected = split_requests as f64 * f64::from(MIRROR_SAMPLE) / 1e6;
    let sd = (expected * (1.0 - f64::from(MIRROR_SAMPLE) / 1e6)).sqrt();
    eprintln!(
        "{} copies of {split_requests} split requests ({:.2}%), {forced_requests} opt-in and \
         {static_requests} static requests",
        copies.len(),
        copies.len() as f64 * 100.0 / split_requests as f64
    );
    assert!(
        (copies.len() as f64 - expected).abs() <= 5.0 * sd,
        "{} copies, expected {expected:.0} +- {:.0}",
        copies.len(),
        5.0 * sd
    );
    let mut mirrored = Vec::with_capacity(copies.len());
    let mut posts = 0;
    for copy in &copies {
        let (user, body) = sent
            .get(&copy.target)
            .unwrap_or_else(|| panic!("a copy of a request the split never served: {copy:?}"));
        assert_eq!(copy.host, "shop.example-shadow", "{copy:?}");
        assert_eq!(
            copy.cookie,
            format!("theme=dark; session=user-{user}"),
            "{copy:?}"
        );
        assert_eq!(copy.method, if body.is_empty() { "GET" } else { "POST" });
        assert_eq!(&copy.body, body, "{copy:?}");
        posts += usize::from(!body.is_empty());
        mirrored.push(copy.target.clone());
    }
    assert!(posts > 0, "no POST was mirrored");
    mirrored.sort_unstable();
    let n = mirrored.len();
    mirrored.dedup();
    assert_eq!(mirrored.len(), n, "a request was mirrored twice");

    // The mirrored requests answered as fast as the rest, though every copy
    // took the mirror's whole timeout.
    let (with, without): (Vec<_>, Vec<_>) = latencies
        .into_iter()
        .partition(|(path, _)| mirrored.binary_search(path).is_ok());
    let with = p99(with.into_iter().map(|(_, t)| t).collect());
    let without = p99(without.into_iter().map(|(_, t)| t).collect());
    eprintln!("p99 with a copy {with:.2?}, without {without:.2?}");
    assert!(
        with < P99_LIMIT && without < P99_LIMIT,
        "p99 with a copy {with:?}, without {without:?}: over {P99_LIMIT:?}"
    );

    // The proxy counted what the clients saw, and the origins served it.
    for cluster in ["stable", "canary"] {
        let seen = answered.get(cluster).copied().unwrap_or(0);
        let series = format!(r#"steer_requests_total{{cluster="{cluster}",code_class="2xx"}}"#);
        assert_eq!(metric(&p, &series), seen, "{series}");
        assert_eq!(counts[cluster].load(Ordering::Relaxed), seen, "{cluster}");
    }
    assert_eq!(
        metric(
            &p,
            r#"steer_requests_total{cluster="shadow",code_class="5xx"}"#
        ),
        0
    );
    assert_eq!(metric(&p, "steer_config_version"), STAGES.len() as u64);
    drop(p);
    let _ = std::fs::remove_dir_all(&dir);
}
