//! End to end: examples/rls_envoy.sh against this build's binary, as CI's
//! demo job runs it: Envoy in Docker with its global rate limit filter
//! asking `edgefront rls` about every request, from an envoyproxy/ratelimit
//! config loaded unchanged. Per-key limits, an unlimited key, a shadow
//! limit, the draft RateLimit headers from the answer's quota, the two
//! sides' counters agreeing, and Envoy failing open while the service is
//! down. Needs Docker, as the limiter's tests/rls_envoy.rs does.

use std::net::TcpListener;
use std::process::Command;

fn free_ports() -> u16 {
    for _ in 0..50 {
        let a = TcpListener::bind("127.0.0.1:0").unwrap();
        let p = a.local_addr().unwrap().port();
        if p < u16::MAX - 3 && (1..4).all(|i| TcpListener::bind(("127.0.0.1", p + i)).is_ok()) {
            return p;
        }
    }
    panic!("no four consecutive free ports");
}

#[test]
fn the_rls_envoy_demo_passes() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
    let out = Command::new("bash")
        .arg(format!("{root}/examples/rls_envoy.sh"))
        .env("EDGEFRONT_BIN", env!("CARGO_BIN_EXE_edgefront"))
        .env("RLS_DEMO_PORT", free_ports().to_string())
        .output()
        .unwrap();
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{stdout}\n{stderr}");
    assert!(!stdout.contains("FAIL"), "{stdout}");
    for want in [
        "  ok    the config's limits: 1\n",
        "  ok    key a, 5 requests: 200 200 200 429 429 \n",
        "  ok    the partner's key is unlimited: 10\n",
        "  ok    X-RateLimit-Limit (Envoy's, from the quota): 3, 3;w=60\n",
        "  ok    it ends the minute: 1\n",
        "  ok    key d, 3 searches: 200 200 200 \n",
        "  ok    edgefront: over the limit: 4\n",
        "  ok    Envoy: over the limit: 4\n",
        "  ok    Envoy: allowed on failure: 2\n",
        "  ok    edgefront is back: key e limited again: 200 200 200 429 \n",
        "\nall checks passed\n",
    ] {
        assert!(stdout.contains(want), "{want:?} in\n{stdout}");
    }
}
