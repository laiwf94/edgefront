//! Nodes on loopback, over real UDP sockets.

use std::time::{Duration, Instant};

use super::*;

const SWIM_KEY: &[u8] = b"the test cluster's membership key!!";
const RING_SECRET: &[u8] = b"the test cluster's ring secret";

fn key(id: u32) -> Key {
    Key {
        id,
        secret: [id as u8 ^ 0x5a; 32],
    }
}

fn loopback() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], 0))
}

/// Quicker SWIM timing than the defaults, so a cluster forms and notices
/// a death in well under a second.
fn fast(id: &str, seeds: &[SocketAddr]) -> NodeConfig {
    let mut cfg = NodeConfig::new(id, loopback(), loopback(), SWIM_KEY, RING_SECRET, key(1));
    cfg.seeds = seeds.to_vec();
    cfg.swim = Settings {
        period: Duration::from_millis(50),
        ping_timeout: Duration::from_millis(20),
        suspicion: Duration::from_millis(300),
        reconnect: Duration::from_millis(100),
        ..Settings::default()
    };
    cfg.max_rates = 4;
    cfg.entries_per_rate = 1024;
    cfg.observe_every = Duration::from_millis(20);
    cfg
}

async fn cluster(n: usize) -> Vec<Node> {
    let first = Node::start(fast("n0", &[])).await.unwrap();
    let seed = first.swim_addr();
    let mut nodes = vec![first];
    for i in 1..n {
        nodes.push(Node::start(fast(&format!("n{i}"), &[seed])).await.unwrap());
    }
    wait_for(|| {
        nodes.iter().all(|m| {
            m.ring_members().len() == n && m.ring_fingerprint() == nodes[0].ring_fingerprint()
        })
    })
    .await;
    nodes
}

async fn wait_for(mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for the cluster"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// A key `nodes[owner]` owns.
fn key_owned_by(nodes: &[Node], owner: usize) -> Vec<u8> {
    (0..10_000)
        .map(|i| format!("tenant:{i}").into_bytes())
        .find(|k| nodes[0].owner_of(k).as_deref() == Some(nodes[owner].id()))
        .expect("some key lands on every node")
}

/// 60 tokens a minute, all of them at once: nothing refills during a
/// test, so what a cluster allows is its burst.
const MINUTE: Rate = Rate::new(60, 60_000_000_000, 60);

/// A change to a valid config, and what the error it makes says.
type Case = (Box<dyn Fn(&mut NodeConfig)>, &'static str);

#[test]
fn config_is_checked() {
    let ok = fast("n0", &[]);
    assert!(ok.validate().is_ok());
    let cases: Vec<Case> = vec![
        (Box::new(|c| c.id.clear()), "node id"),
        (Box::new(|c| c.id = "x".repeat(MAX_ID_LEN + 1)), "node id"),
        (Box::new(|c| c.swim_key.truncate(8)), "SWIM key"),
        (
            Box::new(|c| c.observe_every = Duration::from_millis(1)),
            "observe_every",
        ),
        (
            Box::new(|c| c.observe_every = Duration::from_secs(2)),
            "observe_every",
        ),
        (Box::new(|c| c.max_rates = 0), "max_rates"),
        (
            Box::new(|c| c.limit_advertise = Some(SocketAddr::from(([0, 0, 0, 0], 7947)))),
            "cannot be advertised",
        ),
        (
            Box::new(|c| c.swim_advertise = Some(SocketAddr::from(([10, 0, 0, 1], 0)))),
            "cannot be advertised",
        ),
        (Box::new(|c| c.forward.max_batch = 0), "forwarding"),
        (
            Box::new(|c| c.fallback.member_memory = Duration::ZERO),
            "fallback",
        ),
    ];
    for (change, says) in cases {
        let mut cfg = ok.clone();
        change(&mut cfg);
        let e = cfg.validate().unwrap_err();
        assert!(e.to_string().contains(says), "{e} should say {says}");
    }
    let debug = format!("{ok:?}");
    assert!(debug.contains("n0"));
    assert!(!debug.contains("membership key"), "{debug}");
}

#[tokio::test]
async fn an_unspecified_bind_needs_an_address_to_advertise() {
    let mut cfg = fast("n0", &[]);
    cfg.limit_bind = SocketAddr::from(([0, 0, 0, 0], 0));
    let e = Node::start(cfg.clone()).await.unwrap_err();
    assert!(matches!(e, NodeError::Advertise(_)), "{e}");

    cfg.limit_advertise = Some(SocketAddr::from(([127, 0, 0, 1], 7947)));
    cfg.wire_max_age = Duration::ZERO;
    let e = Node::start(cfg).await.unwrap_err();
    assert!(matches!(e, NodeError::Wire(_)), "{e}");
    assert!(e.to_string().starts_with("sealing: "), "{e}");

    let taken = std::net::UdpSocket::bind(loopback()).unwrap();
    let mut cfg = fast("n0", &[]);
    cfg.swim_bind = taken.local_addr().unwrap();
    let e = Node::start(cfg).await.unwrap_err();
    assert!(matches!(e, NodeError::Io(_)), "{e}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cluster_forms_and_agrees_on_owners() {
    let nodes = cluster(3).await;
    for n in &nodes {
        assert_eq!(n.ring_members(), vec!["n0", "n1", "n2"]);
        assert_eq!(n.members().len(), 3);
        assert_eq!(n.share(), (1, 1));
        assert!(format!("{n:?}").contains(n.id()));
    }
    for owner in 0..3 {
        let k = key_owned_by(&nodes, owner);
        for n in &nodes {
            assert_eq!(n.owner_of(&k).as_deref(), Some(nodes[owner].id()));
        }
    }
    for n in nodes {
        n.leave().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn three_nodes_share_one_limit() {
    let nodes = Arc::new(cluster(3).await);
    let k = key_owned_by(&nodes, 1);
    // 100 requests at each node at once for a key with a burst of 60.
    let mut tasks = Vec::new();
    for i in 0..3 {
        for _ in 0..100 {
            let (nodes, k) = (nodes.clone(), k.clone());
            tasks.push(tokio::spawn(async move {
                let d = nodes[i].decide(&k, 1, MINUTE).await.unwrap();
                (i, d)
            }));
        }
    }
    let mut allowed = 0;
    for t in tasks {
        let (i, d) = t.await.unwrap();
        let expected = if i == 1 { Path::Owned } else { Path::Forwarded };
        assert_eq!(d.path, expected, "node {i}");
        if d.decision.allowed {
            allowed += 1;
        }
    }
    // A token a second refills: at most one more while the test runs.
    assert!((60..=61).contains(&allowed), "allowed {allowed}");
    assert_eq!(nodes[1].stats().owned, 100);
    for i in [0, 2] {
        let s = nodes[i].stats();
        assert_eq!((s.forwarded, s.local, s.timed_out), (100, 0, 0), "{s:?}");
    }
    let (fwd, _) = nodes[0].forwarding_stats().await.unwrap();
    assert!(fwd.batches >= 1 && fwd.answered == 100, "{fwd:?}");
    let (_, resp) = nodes[1].forwarding_stats().await.unwrap();
    assert!(resp.batches >= 2, "{resp:?}");
    assert!(nodes[1].wire_stats().opened >= 2);

    // Bad requests are refused wherever the key is decided.
    let far = key_owned_by(&nodes, 2);
    for (k, cost, refusal) in [
        (Vec::new(), 1, Refusal::InvalidKey),
        (vec![b'k'; MAX_KEY_LEN + 1], 1, Refusal::InvalidKey),
        (far.clone(), 61, Refusal::CostExceedsBurst),
        (key_owned_by(&nodes, 0), 61, Refusal::CostExceedsBurst),
    ] {
        assert_eq!(nodes[0].decide(&k, cost, MINUTE).await, Err(refusal));
    }
    assert_eq!(nodes[0].stats().refused, 4);

    let nodes = Arc::into_inner(nodes).unwrap();
    for n in nodes {
        n.leave().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_dead_owners_keys_are_decided_from_local_shares() {
    let mut nodes = cluster(3).await;
    let k = key_owned_by(&nodes, 2);
    let dead = nodes.pop().unwrap();
    drop(dead);
    // Until SWIM notices, a forward times out and that request alone is
    // decided locally; once it has, every request is.
    wait_for(|| nodes.iter().all(|n| n.share() == (2, 3))).await;
    let mut allowed = [0; 2];
    for (i, n) in nodes.iter().enumerate() {
        for _ in 0..40 {
            let d = n.decide(&k, 1, MINUTE).await.unwrap();
            assert_eq!(d.path, Path::Local);
            allowed[i] += u64::from(d.decision.allowed);
        }
    }
    // A third of the burst of 60 each, and the dead owner's third unused.
    for a in allowed {
        assert!((20..=21).contains(&a), "allowed {allowed:?}");
    }
    for n in &nodes {
        let s = n.stats();
        assert_eq!(s.local, 40, "{s:?}");
        assert!(s.timed_out >= 1, "{s:?}");
        assert!(n.fallback_stats().failures >= 1);
        // The dead member stays on the ring, holding its keys, while the
        // fallback remembers it.
        assert_eq!(n.ring_members().len(), 3);
        assert_eq!(n.owner_of(&k).as_deref(), Some("n2"));
    }
    for n in nodes {
        n.leave().await;
    }
}

/// Cuts `a` off from `b` without SWIM noticing: `b` stops opening the
/// datagrams `a` seals with key 1, so `a`'s forwards time out while SWIM
/// holds `b` alive.
fn cut(b: &Node) {
    b.sealer().add_key(key(2)).unwrap();
    b.sealer().use_key(2).unwrap();
    b.sealer().remove_key(1).unwrap();
}

/// Lets `a` and `b` talk again.
fn heal(a: &Node, b: &Node) {
    a.sealer().add_key(key(2)).unwrap();
    b.sealer().add_key(key(1)).unwrap();
}

/// Forwards from nodes[0] to the owner nodes[1] time out, so nodes[0]
/// grants `grants` tokens of `k` from its local budget.
async fn grant_locally(nodes: &[Node], k: &[u8], grants: u64) {
    cut(&nodes[1]);
    for _ in 0..grants {
        let d = nodes[0].decide(k, 1, MINUTE).await.unwrap();
        assert_eq!(d.path, Path::Local);
        assert!(d.decision.allowed);
    }
    let s = nodes[0].stats();
    assert_eq!((s.local, s.timed_out), (grants, grants), "{s:?}");
    assert!(nodes[1].wire_stats().unknown_key >= grants);
}

/// What the owner can hold of [`MINUTE`]'s burst of 60 at its share, and
/// what `tokens` cost it there. A node that left is still counted for
/// [`FallbackConfig::member_memory`], so once the owner notices it is at
/// half.
fn at_share(owner: &Node, tokens: u64) -> (u64, u64) {
    let (num, den) = owner.share();
    let (num, den) = (num as u64, den as u64);
    (60 * num / den, tokens * num / den)
}

/// What the owner still has of `k`'s burst: a check that takes nothing.
async fn remaining(owner: &Node, k: &[u8]) -> u64 {
    let d = owner.decide(k, 0, MINUTE).await.unwrap();
    assert_eq!(d.path, Path::Owned);
    d.decision.remaining
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_owner_that_answers_again_is_charged_what_was_granted_locally() {
    let nodes = cluster(2).await;
    let k = key_owned_by(&nodes, 1);
    grant_locally(&nodes, &k, 5).await;
    assert_eq!(remaining(&nodes[1], &k).await, 60);

    heal(&nodes[0], &nodes[1]);
    let d = nodes[0].decide(&k, 1, MINUTE).await.unwrap();
    assert_eq!(d.path, Path::Forwarded);
    // The five local grants are charged from a task of their own.
    let deadline = Instant::now() + Duration::from_secs(5);
    while nodes[0].stats().charges_booked == 0 {
        assert!(Instant::now() < deadline, "no charge booked");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    // The forwarded token and the five charged ones.
    let left = remaining(&nodes[1], &k).await;
    assert!((54..=55).contains(&left), "{left} left");
    assert_eq!(nodes[0].fallback_stats().recoveries, 1);
    for n in nodes {
        n.leave().await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_node_that_leaves_hands_over_its_local_grants() {
    let mut nodes = cluster(2).await;
    let k = key_owned_by(&nodes, 1);
    grant_locally(&nodes, &k, 7).await;
    heal(&nodes[0], &nodes[1]);
    let leaving = nodes.remove(0);
    let inner = leaving.inner.clone();
    leaving.leave().await;
    assert_eq!(inner.counters.charges_booked.load(Ordering::Relaxed), 1);
    assert_eq!(inner.fallback.keys(), 0);
    wait_for(|| nodes[0].share() == (1, 2)).await;
    let left = remaining(&nodes[0], &k).await;
    let (cap, charged) = at_share(&nodes[0], 7);
    assert!(
        (cap - charged - 1..=cap - charged).contains(&left),
        "{left} left of {cap}"
    );
    nodes.pop().unwrap().leave().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_charge_that_cannot_be_delivered_is_kept() {
    let mut nodes = cluster(2).await;
    let k = key_owned_by(&nodes, 1);
    grant_locally(&nodes, &k, 3).await;
    // Still cut off: the charges time out and go back to the budget.
    let leaving = nodes.remove(0);
    let inner = leaving.inner.clone();
    leaving.leave().await;
    let s = NodeStats {
        charges_restored: inner.counters.charges_restored.load(Ordering::Relaxed),
        ..NodeStats::default()
    };
    assert_eq!(s.charges_restored, 1);
    assert_eq!(inner.fallback.keys(), 1);
    wait_for(|| nodes[0].share() == (1, 2)).await;
    let left = remaining(&nodes[0], &k).await;
    assert_eq!(left, at_share(&nodes[0], 0).0);
    nodes.pop().unwrap().leave().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn forged_datagrams_are_never_decided() {
    let nodes = cluster(2).await;
    let k = key_owned_by(&nodes, 1);
    let attacker = tokio::net::UdpSocket::bind(loopback()).await.unwrap();
    let frame = forward::encode_request(
        1,
        0,
        &[Item {
            key: k.clone(),
            cost: 60,
            rate: MINUTE,
        }],
    );
    attacker
        .send_to(&frame, nodes[1].limit_addr())
        .await
        .unwrap();
    let mut forged = frame.clone();
    forged.extend_from_slice(&[0u8; 46]);
    attacker
        .send_to(&forged, nodes[1].limit_addr())
        .await
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let w = nodes[1].wire_stats();
        if w.malformed + w.unknown_key + w.forged >= 2 {
            break;
        }
        assert!(Instant::now() < deadline, "{w:?}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert_eq!(remaining(&nodes[1], &k).await, 60);
    for n in nodes {
        n.leave().await;
    }
}
