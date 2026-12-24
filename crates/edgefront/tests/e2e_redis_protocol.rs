//! End to end: examples/redis_protocol.sh against this build's binary, as
//! CI's demo job runs it. A small app limits through Redis, then Redis
//! stops and `edgefront rls --redis` takes its port while the app keeps
//! running: the same fixed windows and 429s, a window ending on its
//! EXPIRE, redis-cell's CL.THROTTLE without the module, the password
//! checked, and an unserved command refused on a connection that stays
//! open. Needs redis-server, redis-cli, python3 and curl on PATH.

use std::net::TcpListener;
use std::process::Command;

fn free_ports() -> u16 {
    for _ in 0..50 {
        let a = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = a.local_addr().unwrap().port();
        if p < u16::MAX - 2 && (1..3).all(|i| TcpListener::bind(("127.0.0.1", p + i)).is_ok()) {
            return p;
        }
    }
    panic!("no three consecutive free ports");
}

#[test]
fn the_redis_protocol_demo_passes() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let out = Command::new("bash")
        .arg(format!("{root}/examples/redis_protocol.sh"))
        .env("EDGEFRONT_BIN", env!("CARGO_BIN_EXE_edgefront"))
        .env("REDIS_DEMO_PORT", free_ports().to_string())
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(!stdout.contains("FAIL"), "{stdout}");
    for want in [
        "  ok    Redis counted key a: 8\n",
        "  ok    login without redis-cell: 503 \n",
        "  ok    the same app process: running\n",
        "  ok    connections the app opened, before and after: 2\n",
        "3. the same requests, the same answers\n  ok    key a, 7 requests: 200 200 200 200 200 429 429 \n",
        "  ok    key a's window has ended: 200 200 \n",
        "  ok    user x, 5 attempts: 200 200 200 429 429 \n",
        "  ok    redis-cell's answer for user z: 0 3 2 -1 60 \n",
        "  ok    a wrong password: WRONGPASS\n",
        "  ok    and the connection still answers: PONG\n",
        "\nall checks passed\n",
    ] {
        assert!(stdout.contains(want), "{want:?} in\n{stdout}");
    }
}
