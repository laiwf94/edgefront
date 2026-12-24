mod common;

use std::sync::atomic::Ordering;
use std::time::Duration;

use cachet::config::Secrets;
use cachet::node;
use common::{Scratch, TOKEN, TestOrigin, handler, http, node_config, reply, secrets};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn bearer() -> String {
    format!("Bearer {TOKEN}")
}

#[tokio::test]
async fn serves_over_tcp_and_purges_through_the_admin_api() {
    let o = TestOrigin::start(handler(|_, _| {
        reply(
            200,
            &[
                ("cache-control", "max-age=60"),
                ("surrogate-key", "product-7"),
            ],
            "page",
        )
    }))
    .await;
    let n = node::start(&node_config("edge-a", &[o.addr], ""), &secrets())
        .await
        .unwrap();
    let first = http("GET", n.proxy_addr, "/p/7", &[], "").await;
    assert_eq!(first.body, "page");
    assert!(first.cache_status().starts_with("edge-a; fwd=miss"));
    assert!(
        http("GET", n.proxy_addr, "/p/7", &[], "")
            .await
            .cache_status()
            .starts_with("edge-a; hit")
    );

    let auth = bearer();
    let purged = http(
        "POST",
        n.admin_addr,
        "/purge",
        &[("authorization", &auth)],
        r#"{"tags": ["product-7"]}"#,
    )
    .await;
    assert_eq!(purged.status, 200);
    let purged: serde_json::Value = serde_json::from_slice(&purged.body).unwrap();
    assert_eq!(
        (purged["removed"].as_u64(), purged["targets"].as_u64()),
        (Some(1), Some(1))
    );
    assert!(
        http("GET", n.proxy_addr, "/p/7", &[], "")
            .await
            .cache_status()
            .contains("fwd=miss")
    );
    let by_url = http(
        "POST",
        n.admin_addr,
        "/purge",
        &[("authorization", &auth)],
        r#"{"urls": ["http://example.com/p/7"]}"#,
    )
    .await;
    let by_url: serde_json::Value = serde_json::from_slice(&by_url.body).unwrap();
    assert_eq!(by_url["removed"], 1);
    assert_eq!(o.hits(), 2);
    assert_eq!(n.proxy.metrics.purges_local.load(Ordering::Relaxed), 2);
    n.shutdown().await;
}

#[tokio::test]
async fn admin_endpoints_and_their_errors() {
    let o = TestOrigin::start(handler(|_, _| reply(200, &[], "x"))).await;
    let n = node::start(&node_config("edge-a", &[o.addr], ""), &secrets())
        .await
        .unwrap();
    let a = n.admin_addr;
    assert_eq!(http("GET", a, "/healthz", &[], "").await.body, "ok\n");
    http("GET", n.proxy_addr, "/warm", &[], "").await;
    let metrics = http("GET", a, "/metrics", &[], "").await;
    assert_eq!(metrics.header("content-type"), "text/plain; version=0.0.4");
    let text = String::from_utf8(metrics.body.to_vec()).unwrap();
    assert!(
        text.contains("cachet_requests_total{outcome=\"miss\"} 1"),
        "{text}"
    );
    assert!(text.contains("cachet_origin_up{origin=\"origin0\"} 1"));

    let body = r#"{"tags": ["a"]}"#;
    let missing = http("POST", a, "/purge", &[], body).await;
    assert_eq!(missing.status, 401);
    assert_eq!(missing.header("www-authenticate"), "Bearer");
    assert_eq!(
        http(
            "POST",
            a,
            "/purge",
            &[("authorization", "Bearer wrong")],
            body
        )
        .await
        .status,
        401
    );
    assert_eq!(
        http("POST", a, "/purge", &[("authorization", TOKEN)], body)
            .await
            .status,
        401
    );
    let auth = bearer();
    let bad = http("POST", a, "/purge", &[("authorization", &auth)], "{").await;
    assert_eq!(bad.status, 400);
    assert!(String::from_utf8_lossy(&bad.body).contains("invalid purge request"));
    let huge: &'static str =
        Box::leak(format!(r#"{{"tags": ["{}"]}}"#, "x".repeat(70_000)).into_boxed_str());
    assert_eq!(
        http("POST", a, "/purge", &[("authorization", &auth)], huge)
            .await
            .status,
        413
    );
    assert_eq!(http("GET", a, "/purge", &[], "").await.status, 405);
    assert_eq!(http("GET", a, "/other", &[], "").await.status, 404);
    n.shutdown().await;
}

#[tokio::test]
async fn the_eviction_policy_switches_while_the_node_serves() {
    let o = TestOrigin::start(handler(|_, _| {
        reply(200, &[("cache-control", "max-age=60")], "page")
    }))
    .await;
    let n = node::start(
        &node_config("edge-a", &[o.addr], "[cache]\neviction = \"sieve\"\n"),
        &secrets(),
    )
    .await
    .unwrap();
    let (a, p) = (n.admin_addr, n.proxy_addr);
    let policy = |got: common::Got| -> serde_json::Value {
        assert_eq!(got.status, 200, "{:?}", String::from_utf8_lossy(&got.body));
        serde_json::from_slice(&got.body).unwrap()
    };
    assert_eq!(
        policy(http("GET", a, "/eviction", &[], "").await)["policy"],
        "sieve"
    );
    for i in 0..20 {
        http("GET", p, &format!("/p/{i}"), &[], "").await;
    }
    let auth = bearer();
    for (to, from) in [
        ("wtinylfu", "sieve"),
        ("s3fifo", "wtinylfu"),
        ("sieve", "s3fifo"),
    ] {
        let body = format!(r#"{{"policy": "{to}"}}"#);
        let body: &'static str = Box::leak(body.into_boxed_str());
        let changed = policy(http("PUT", a, "/eviction", &[("authorization", &auth)], body).await);
        assert_eq!(
            (changed["policy"].as_str(), changed["previous"].as_str()),
            (Some(to), Some(from))
        );
        assert_eq!(
            policy(http("GET", a, "/eviction", &[], "").await)["policy"],
            to
        );
        // Every stored object survived the switch and is still a hit.
        for i in 0..20 {
            let got = http("GET", p, &format!("/p/{i}"), &[], "").await;
            assert!(
                got.cache_status().starts_with("edge-a; hit"),
                "{to}: {}",
                got.cache_status()
            );
        }
    }
    assert_eq!(o.hits(), 20);
    assert_eq!(n.proxy.cache.memory().len(), 20);

    let put = async |headers: &[(&str, &str)], body: &'static str| {
        http("PUT", a, "/eviction", headers, body).await.status
    };
    let authorized = [("authorization", auth.as_str())];
    assert_eq!(put(&[], r#"{"policy": "sieve"}"#).await, 401);
    let bad = http("PUT", a, "/eviction", &authorized, r#"{"policy": "lru"}"#).await;
    assert_eq!(bad.status, 400);
    assert!(String::from_utf8_lossy(&bad.body).contains("invalid eviction request"));
    assert_eq!(
        put(&authorized, r#"{"policy": "sieve", "x": 1}"#).await,
        400
    );
    let huge: &'static str = Box::leak("x".repeat(4_096).into_boxed_str());
    assert_eq!(put(&authorized, huge).await, 413);
    assert_eq!(http("POST", a, "/eviction", &[], "").await.status, 405);
    n.shutdown().await;

    let n = node::start(&node_config("edge-a", &[o.addr], ""), &Secrets::default())
        .await
        .unwrap();
    assert_eq!(
        policy(http("GET", n.admin_addr, "/eviction", &[], "").await)["policy"],
        "s3fifo"
    );
    let off = http(
        "PUT",
        n.admin_addr,
        "/eviction",
        &[("authorization", "Bearer anything")],
        r#"{"policy": "sieve"}"#,
    )
    .await;
    assert_eq!(off.status, 403);
    n.shutdown().await;
}

#[tokio::test]
async fn second_hit_admission_writes_only_objects_requested_again() {
    let o = TestOrigin::start(handler(|_, _| {
        reply(200, &[("cache-control", "max-age=60")], "page")
    }))
    .await;
    let dir = Scratch::new("admission");
    let disk = format!(
        "[cache.disk]\npath = \"{}\"\nmax_bytes = 100000000\nadmission = \"second-hit\"\nadmission_window = 1000\n",
        dir.0.join("cache").display()
    );
    let n = node::start(&node_config("edge-a", &[o.addr], &disk), &secrets())
        .await
        .unwrap();
    let p = n.proxy_addr;
    for i in 0..10 {
        let got = http("GET", p, &format!("/p/{i}"), &[], "").await;
        assert!(got.cache_status().contains("fwd=miss"));
    }
    // Three are requested again: memory hits, which queue their writes.
    for i in 0..3 {
        let got = http("GET", p, &format!("/p/{i}"), &[], "").await;
        assert!(got.cache_status().starts_with("edge-a; hit"));
    }
    let cache = &n.proxy.cache;
    cache.flush().await;
    assert_eq!(o.hits(), 10);
    assert_eq!(cache.memory().len(), 10);
    let disk = cache.disk().unwrap();
    assert_eq!(disk.len(), 3);
    assert!((0..3).all(|i| disk.contains(&format!("example.com/p/{i}"))));
    let m = http("GET", n.admin_addr, "/metrics", &[], "").await;
    let text = String::from_utf8_lossy(&m.body);
    for line in [
        "cachet_disk_writes_total 3",
        "cachet_disk_held_back_total 10",
        "cachet_disk_admitted_late_total 3",
    ] {
        assert!(text.contains(line), "{line} missing from:\n{text}");
    }
    n.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir.0);
}

/// Four disks behind one node: objects spread over all of them, `GET
/// /disks` reports each, and an operator excludes one and includes it
/// again over the admin API. The exclusion survives a restart, the
/// excluded disk's objects become misses and nothing is answered 5xx.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_node_spreads_objects_over_its_disks_and_takes_disk_commands() {
    let o = TestOrigin::start(handler(|_, _| {
        reply(200, &[("cache-control", "max-age=600")], "page")
    }))
    .await;
    let dir = Scratch::new("disks");
    let mut disks = String::from("[cache.disk]\nreaders = 2\n");
    for i in 0..4 {
        disks.push_str(&format!(
            "[[cache.disk.devices]]\npath = \"{}\"\nmax_bytes = 100000000\n",
            dir.0.join(format!("d{i}")).display()
        ));
    }
    let config = node_config("edge-a", &[o.addr], &disks);
    let n = node::start(&config, &secrets()).await.unwrap();
    let (a, p) = (n.admin_addr, n.proxy_addr);
    const OBJECTS: usize = 80;
    for i in 0..OBJECTS {
        let got = http("GET", p, &format!("/p/{i}"), &[], "").await;
        assert_eq!(got.status, 200);
    }
    n.proxy.cache.flush().await;
    let listing = |got: common::Got| -> serde_json::Value {
        assert_eq!(got.status, 200, "{}", String::from_utf8_lossy(&got.body));
        serde_json::from_slice(&got.body).unwrap()
    };
    let before = listing(http("GET", a, "/disks", &[], "").await);
    assert_eq!(before["eligible"], 4);
    let objects: Vec<u64> = before["disks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["objects"].as_u64().unwrap())
        .collect();
    assert_eq!(objects.iter().sum::<u64>(), OBJECTS as u64);
    assert!(objects.iter().all(|&n| n > 0), "{objects:?}");
    assert_eq!(before["disks"][2]["state"], "ok");
    assert_eq!(before["disks"][2]["capacity"], 100_000_000);

    let auth = bearer();
    let authorized = [("authorization", auth.as_str())];
    let post = async |path: &str, headers: &[(&str, &str)], body: &'static str| {
        http("POST", a, path, headers, body).await
    };
    assert_eq!(
        post("/disks/exclude", &[], r#"{"disk": 1}"#).await.status,
        401
    );
    let bad = post(
        "/disks/exclude",
        &authorized,
        r#"{"disk": 1, "path": "/x"}"#,
    )
    .await;
    assert_eq!(bad.status, 400);
    assert_eq!(
        post("/disks/exclude", &authorized, r#"{"disk": 9}"#)
            .await
            .status,
        404
    );
    let out = listing(post("/disks/exclude", &authorized, r#"{"disk": 1}"#).await);
    assert_eq!(out["changed"], true);
    assert_eq!(out["disk"]["state"], "excluded");
    assert!(out["disk"]["reason"].as_str().unwrap().contains("operator"));
    let again = listing(post("/disks/exclude", &authorized, r#"{"disk": 1}"#).await);
    assert_eq!(again["changed"], false);
    assert_eq!(
        listing(http("GET", a, "/disks", &[], "").await)["eligible"],
        3
    );
    let m = http("GET", a, "/metrics", &[], "").await;
    let text = String::from_utf8_lossy(&m.body);
    let d1 = dir.0.join("d1");
    for line in [
        "cachet_disks_eligible 3".to_string(),
        format!(
            "cachet_disk_excluded{{disk=\"1\",path=\"{}\"}} 1",
            d1.display()
        ),
        format!(
            "cachet_disk_queue_depth{{disk=\"0\",path=\"{}\",queue=\"read\"}} 0",
            dir.0.join("d0").display()
        ),
    ] {
        assert!(text.contains(&line), "{line} missing from:\n{text}");
    }
    n.shutdown().await;

    // After a restart memory is empty: the three disks in use answer their
    // objects, disk 1's are misses fetched again, and nothing fails.
    let fetched = o.hits();
    let n = node::start(&config, &secrets()).await.unwrap();
    let (a, p) = (n.admin_addr, n.proxy_addr);
    let listed = listing(http("GET", a, "/disks", &[], "").await);
    assert_eq!(listed["eligible"], 3);
    assert!(
        listed["disks"][1]["reason"]
            .as_str()
            .unwrap()
            .contains("before the restart")
    );
    for i in 0..OBJECTS {
        let got = http("GET", p, &format!("/p/{i}"), &[], "").await;
        assert_eq!(got.status, 200);
    }
    assert_eq!(o.hits() - fetched, objects[1] as usize);
    assert_eq!(
        n.proxy.cache.stats.disk_hits.load(Ordering::Relaxed),
        (OBJECTS as u64) - objects[1]
    );

    // Included again by path, empty; in use already is no change.
    let body: &'static str =
        Box::leak(format!(r#"{{"path": "{}"}}"#, d1.display()).into_boxed_str());
    let a2 = n.admin_addr;
    let included = http("POST", a2, "/disks/include", &authorized, body).await;
    let included = listing(included);
    assert_eq!(included["changed"], true);
    assert_eq!(included["disk"]["state"], "ok");
    assert_eq!(included["disk"]["objects"], 0);
    let same = listing(http("POST", a2, "/disks/include", &authorized, body).await);
    assert_eq!(same["changed"], false);
    // The objects fetched again while disk 1 was out went to the other
    // disks; including it asked for a rebalance, which moves them back.
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let listed = loop {
        let listed = listing(http("GET", a2, "/disks", &[], "").await);
        let r = &listed["rebalance"];
        if r["passes"] == 2 && r["state"] == "done" {
            break listed;
        }
        assert!(std::time::Instant::now() < deadline, "{listed}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!(listed["eligible"], 4);
    let r = &listed["rebalance"];
    assert_eq!(r["planned_keys"], objects[1]);
    assert_eq!(r["moved_keys"], objects[1]);
    assert_eq!(r["failed_keys"], 0);
    assert_eq!(r["bytes_per_sec"], 64 << 20);
    assert_eq!(listed["disks"][1]["objects"], objects[1]);
    n.shutdown().await;
    // After a restart every object is a disk hit, on its placed disk, and
    // the start's pass finds nothing left to move.
    let fetched = o.hits();
    let n = node::start(&config, &secrets()).await.unwrap();
    for i in 0..OBJECTS {
        let got = http("GET", n.proxy_addr, &format!("/p/{i}"), &[], "").await;
        assert_eq!(got.status, 200);
    }
    assert_eq!(o.hits(), fetched);
    assert_eq!(
        n.proxy.cache.stats.disk_hits.load(Ordering::Relaxed),
        OBJECTS as u64
    );
    let r = listing(http("GET", n.admin_addr, "/disks", &[], "").await)["rebalance"].clone();
    assert_eq!(r["planned_keys"], 0);
    n.shutdown().await;

    // Without a disk tier there are no disks to list or change.
    let n = node::start(&node_config("edge-a", &[o.addr], ""), &secrets())
        .await
        .unwrap();
    assert_eq!(
        http("GET", n.admin_addr, "/disks", &[], "").await.status,
        404
    );
    let none = http(
        "POST",
        n.admin_addr,
        "/disks/include",
        &authorized,
        r#"{"disk": 0}"#,
    )
    .await;
    assert_eq!(none.status, 404);
    n.shutdown().await;
    let _ = std::fs::remove_dir_all(&dir.0);
}

#[tokio::test]
async fn purge_is_off_without_a_token() {
    let o = TestOrigin::start(handler(|_, _| reply(200, &[], "x"))).await;
    let n = node::start(&node_config("edge-a", &[o.addr], ""), &Secrets::default())
        .await
        .unwrap();
    let got = http(
        "POST",
        n.admin_addr,
        "/purge",
        &[("authorization", "Bearer anything")],
        r#"{"tags":["a"]}"#,
    )
    .await;
    assert_eq!(got.status, 403);
    n.shutdown().await;
}

#[tokio::test]
async fn oversized_request_heads_are_refused() {
    let o = TestOrigin::start(handler(|_, _| reply(200, &[], "x"))).await;
    let n = node::start(
        &node_config("edge-a", &[o.addr], "[limits]\nmax_header_bytes = 8192\n"),
        &secrets(),
    )
    .await
    .unwrap();
    let mut s = TcpStream::connect(n.proxy_addr).await.unwrap();
    let head = format!(
        "GET / HTTP/1.1\r\nhost: example.com\r\nx-big: {}\r\n\r\n",
        "a".repeat(20_000)
    );
    let _ = s.write_all(head.as_bytes()).await;
    let mut buf = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(2), s.read_to_end(&mut buf)).await;
    let text = String::from_utf8_lossy(&buf);
    assert!(text.starts_with("HTTP/1.1 431"), "{text}");
    assert_eq!(o.hits(), 0);
    n.shutdown().await;
}

#[tokio::test]
async fn garbage_from_a_client_gets_400() {
    let o = TestOrigin::start(handler(|_, _| reply(200, &[], "x"))).await;
    let n = node::start(&node_config("edge-a", &[o.addr], ""), &secrets())
        .await
        .unwrap();
    let mut s = TcpStream::connect(n.proxy_addr).await.unwrap();
    s.write_all(b"\x00\x01\x02 nonsense\r\n\r\n").await.unwrap();
    let mut buf = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(2), s.read_to_end(&mut buf)).await;
    assert!(String::from_utf8_lossy(&buf).starts_with("HTTP/1.1 400"));
    n.shutdown().await;
}

#[tokio::test]
async fn shutdown_lets_open_requests_finish() {
    let o = TestOrigin::start(handler(|_, _| reply(200, &[], "slow"))).await;
    o.set_delay(Duration::from_millis(300));
    let n = node::start(&node_config("edge-a", &[o.addr], ""), &secrets())
        .await
        .unwrap();
    let addr = n.proxy_addr;
    let in_flight = tokio::spawn(async move { http("GET", addr, "/slow", &[], "").await });
    tokio::time::sleep(Duration::from_millis(100)).await;
    n.shutdown().await;
    let got = in_flight.await.unwrap();
    assert_eq!(got.status, 200);
    assert_eq!(got.body, "slow");
    assert!(
        TcpStream::connect(addr).await.is_err(),
        "still accepting after shutdown"
    );
}

/// Reads one response from a keep-alive connection: the head up to the
/// blank line, then a `content-length` body.
async fn read_response(s: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") {
        assert_eq!(s.read(&mut byte).await.unwrap(), 1, "closed mid-head");
        buf.push(byte[0]);
    }
    let head = String::from_utf8(buf).unwrap();
    let len = head
        .lines()
        .find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse::<usize>().unwrap())
        })
        .unwrap_or(0);
    let mut body = vec![0u8; len];
    s.read_exact(&mut body).await.unwrap();
    head + &String::from_utf8(body).unwrap()
}

/// How long a connection that has just had a response takes to be closed
/// by the node, if it is closed within `limit`.
async fn closed_within(s: &mut TcpStream, limit: Duration) -> Option<Duration> {
    let started = std::time::Instant::now();
    let mut rest = Vec::new();
    match tokio::time::timeout(limit, s.read_to_end(&mut rest)).await {
        Ok(_) => {
            assert!(rest.is_empty(), "unexpected bytes: {rest:?}");
            Some(started.elapsed())
        }
        Err(_) => None,
    }
}

const GET_KEEP_ALIVE: &[u8] = b"GET /k HTTP/1.1\r\nhost: example.com\r\n\r\n";

#[tokio::test]
async fn silent_keep_alive_connections_close_after_the_header_timeout() {
    let o = TestOrigin::start(handler(|_, _| reply(200, &[], "k"))).await;
    let mut c = node_config("edge-a", &[o.addr], "");
    c.timeouts.client_header_ms = 300;
    let n = node::start(&c, &secrets()).await.unwrap();

    // As in cachet's accept loop: with no idle_ms, a keep-alive connection
    // that stays silent for client_header_ms is closed.
    let mut s = TcpStream::connect(n.proxy_addr).await.unwrap();
    s.write_all(GET_KEEP_ALIVE).await.unwrap();
    assert!(read_response(&mut s).await.ends_with("\r\n\r\nk"));
    let waited = closed_within(&mut s, Duration::from_secs(5)).await.unwrap();
    assert!(waited >= Duration::from_millis(200), "{waited:?}");

    // Half a head, then silence: closed without a response.
    let mut s = TcpStream::connect(n.proxy_addr).await.unwrap();
    s.write_all(b"GET /k HTTP/1.1\r\nhost").await.unwrap();
    let waited = closed_within(&mut s, Duration::from_secs(5)).await.unwrap();
    assert!(waited >= Duration::from_millis(200), "{waited:?}");
    n.shutdown().await;
}

#[tokio::test]
async fn idle_ms_keeps_connections_open_longer_than_the_header_timeout() {
    let o = TestOrigin::start(handler(|_, _| reply(200, &[], "k"))).await;
    let mut c = node_config("edge-a", &[o.addr], "");
    c.timeouts.client_header_ms = 200;
    c.timeouts.idle_ms = Some(5_000);
    let n = node::start(&c, &secrets()).await.unwrap();
    let mut s = TcpStream::connect(n.proxy_addr).await.unwrap();
    s.write_all(GET_KEEP_ALIVE).await.unwrap();
    read_response(&mut s).await;
    // Well past the header timeout, the idle connection is still served.
    tokio::time::sleep(Duration::from_millis(600)).await;
    s.write_all(GET_KEEP_ALIVE).await.unwrap();
    assert!(read_response(&mut s).await.ends_with("\r\n\r\nk"));
    // A head that starts and stalls still gets only the header timeout.
    s.write_all(b"GET /k HTTP/1.1\r\n").await.unwrap();
    let waited = closed_within(&mut s, Duration::from_secs(3)).await.unwrap();
    assert!(waited < Duration::from_secs(2), "{waited:?}");
    n.shutdown().await;
}

#[tokio::test]
async fn shutdown_closes_idle_connections_and_ends_busy_ones_after_their_request() {
    let o = TestOrigin::start(handler(|_, _| reply(200, &[], "slow"))).await;
    o.set_delay(Duration::from_millis(400));
    let n = node::start(&node_config("edge-a", &[o.addr], ""), &secrets())
        .await
        .unwrap();
    let mut idle = TcpStream::connect(n.proxy_addr).await.unwrap();
    let mut busy = TcpStream::connect(n.proxy_addr).await.unwrap();
    busy.write_all(GET_KEEP_ALIVE).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let started = std::time::Instant::now();
    let shutdown = tokio::spawn(n.shutdown());

    // The idle connection is closed at once, the busy one gets its response
    // with `Connection: close` and is then closed.
    let waited = closed_within(&mut idle, Duration::from_secs(1))
        .await
        .unwrap();
    assert!(waited < Duration::from_millis(300), "{waited:?}");
    let resp = read_response(&mut busy).await;
    assert!(resp.starts_with("HTTP/1.1 200"), "{resp}");
    assert!(
        resp.to_ascii_lowercase().contains("connection: close"),
        "{resp}"
    );
    assert!(resp.ends_with("\r\n\r\nslow"), "{resp}");
    assert!(
        closed_within(&mut busy, Duration::from_secs(1))
            .await
            .is_some()
    );
    shutdown.await.unwrap();
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn shutdown_closes_requests_still_open_after_shutdown_ms() {
    let o = TestOrigin::start(handler(|_, _| reply(200, &[], "late"))).await;
    o.set_delay(Duration::from_secs(10));
    let mut c = node_config("edge-a", &[o.addr], "");
    c.timeouts.shutdown_ms = 300;
    c.timeouts.response_ms = 30_000;
    let n = node::start(&c, &secrets()).await.unwrap();
    let mut s = TcpStream::connect(n.proxy_addr).await.unwrap();
    s.write_all(GET_KEEP_ALIVE).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    let started = std::time::Instant::now();
    n.shutdown().await;
    let waited = started.elapsed();
    assert!(waited >= Duration::from_millis(250), "{waited:?}");
    assert!(waited < Duration::from_secs(3), "{waited:?}");
    // The hung request's connection was closed, not left running.
    assert!(
        closed_within(&mut s, Duration::from_secs(1))
            .await
            .is_some()
    );
}

#[tokio::test]
async fn startup_failures_are_reported() {
    let o = TestOrigin::start(handler(|_, _| reply(200, &[], "x"))).await;
    let peers = "[[peers]]\nname = \"edge-b\"\nurl = \"http://127.0.0.1:1\"\n";
    let err = node::start(
        &node_config("edge-a", &[o.addr], peers),
        &Secrets::default(),
    )
    .await
    .err()
    .unwrap();
    assert!(err.contains("CACHET_CLUSTER_SECRET"));

    let blocker = std::env::temp_dir().join(format!("cachet-blocked-{}", std::process::id()));
    std::fs::write(&blocker, b"file").unwrap();
    let disk = format!(
        "[cache.disk]\npath = \"{}\"\nmax_bytes = 100000000\n",
        blocker.display()
    );
    let err = node::start(&node_config("edge-a", &[o.addr], &disk), &secrets())
        .await
        .err()
        .unwrap();
    assert!(err.contains("disk tier"), "{err}");
    std::fs::remove_file(&blocker).unwrap();

    let taken = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = node_config("edge-a", &[o.addr], "");
    config.listen = taken.local_addr().unwrap();
    let err = node::start(&config, &secrets()).await.err().unwrap();
    assert!(err.contains("cannot listen"), "{err}");
}

#[tokio::test]
async fn starts_on_listeners_it_is_given() {
    let o = TestOrigin::start(handler(|_, _| {
        reply(200, &[("cache-control", "max-age=60")], "page")
    }))
    .await;
    // The config names ports that are taken; the node never binds them.
    let taken = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut config = node_config("edge-a", &[o.addr], "");
    config.listen = taken.local_addr().unwrap();
    config.admin_listen = taken.local_addr().unwrap();
    let listeners = node::Listeners {
        proxy: tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(),
        admin: tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(),
        gossip: None,
    };
    let (proxy, admin) = (
        listeners.proxy.local_addr().unwrap(),
        listeners.admin.local_addr().unwrap(),
    );
    let n = node::start_with(&config, &secrets(), listeners)
        .await
        .unwrap();
    assert_eq!((n.proxy_addr, n.admin_addr), (proxy, admin));
    http("GET", proxy, "/a", &[], "").await;
    assert!(
        http("GET", proxy, "/a", &[], "")
            .await
            .cache_status()
            .contains("hit")
    );
    assert_eq!(http("GET", admin, "/healthz", &[], "").await.status, 200);
    n.shutdown().await;

    // A config that fails validation is refused before the listeners serve.
    let listeners = node::Listeners {
        proxy: tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(),
        admin: tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap(),
        gossip: None,
    };
    let peers = "[[peers]]\nname = \"edge-b\"\nurl = \"http://127.0.0.1:1\"\n";
    let err = node::start_with(
        &node_config("edge-a", &[o.addr], peers),
        &Secrets::default(),
        listeners,
    )
    .await
    .err()
    .unwrap();
    assert!(err.contains("CACHET_CLUSTER_SECRET"), "{err}");
}
