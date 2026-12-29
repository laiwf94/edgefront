use std::collections::HashSet;
use std::net::{Ipv6Addr, SocketAddr};
use std::sync::Arc;

use proptest::prelude::*;

use super::*;
use crate::clock::ManualClock;

/// 2023-11-14, in nanoseconds since the Unix epoch.
const T0: u64 = 1_700_000_000_000_000_000;
const MS: u64 = 1_000_000;
const SEC: u64 = 1_000 * MS;

fn addr(i: u8) -> SocketAddr {
    SocketAddr::from(([10, 0, 0, i], 7947))
}

fn key(id: u32, fill: u8) -> Key {
    Key {
        id,
        secret: [fill; SECRET_LEN],
    }
}

fn clock() -> Arc<ManualClock> {
    Arc::new(ManualClock::new(T0))
}

/// The sealer of node `i`, with sender id `i`, holding `k`.
fn node(i: u8, k: Key, clock: &Arc<ManualClock>) -> Sealer {
    Sealer::with_sender(WireConfig::new(addr(i)), k, clock.clone(), u64::from(i)).unwrap()
}

fn pair() -> (Sealer, Sealer, Arc<ManualClock>) {
    let c = clock();
    (node(1, key(7, 0xAA), &c), node(2, key(7, 0xAA), &c), c)
}

// ---------------------------------------------------------------------------
// Sealing and opening

#[test]
fn a_frame_sealed_for_a_node_opens_there_once() {
    let (a, b, _) = pair();
    let frame = b"a forwarding frame".to_vec();
    let d = a.seal_to(addr(2), &frame).unwrap();
    assert_eq!(d.len(), frame.len() + OVERHEAD);
    assert_eq!(
        read_header(&d).unwrap(),
        WireHeader {
            key_id: 7,
            sender: 1,
            counter: 0,
            sealed_at_ms: T0 / MS,
        }
    );
    // The frame does not travel in the clear.
    assert!(!d.windows(frame.len()).any(|w| w == frame));
    assert_eq!(b.open_datagram(&d), Ok(frame.clone()));
    assert_eq!(b.open_datagram(&d), Err(Rejection::Replayed));
    let next = a.seal_to(addr(2), &frame).unwrap();
    assert_eq!(read_header(&next).unwrap().counter, 1);
    assert_ne!(next[HEADER_LEN..], d[HEADER_LEN..]);
    assert_eq!(b.open_datagram(&next), Ok(frame));
    // An empty frame seals and opens too.
    let empty = a.seal_to(addr(2), &[]).unwrap();
    assert_eq!(empty.len(), OVERHEAD);
    assert_eq!(b.open_datagram(&empty), Ok(Vec::new()));
}

#[test]
fn every_changed_byte_is_refused_and_moves_nothing() {
    let (a, b, _) = pair();
    let d = a.seal_to(addr(2), b"0123456789abcdef").unwrap();
    for i in 0..d.len() {
        for bit in [0x01, 0x80] {
            let mut forged = d.clone();
            forged[i] ^= bit;
            let got = b.open_datagram(&forged);
            assert!(got.is_err(), "byte {i} bit {bit:#x} opened");
        }
    }
    for len in 0..d.len() {
        assert!(b.open_datagram(&d[..len]).is_err(), "{len} bytes opened");
    }
    let mut longer = d.clone();
    longer.push(0);
    assert_eq!(b.open_datagram(&longer), Err(Rejection::Forged));
    // None of those moved the window or left a sender behind.
    assert_eq!(b.stats().senders, 0);
    assert_eq!(b.open_datagram(&d), Ok(b"0123456789abcdef".to_vec()));
}

#[test]
fn headers_that_are_not_this_format_are_malformed() {
    let (a, b, _) = pair();
    let d = a.seal_to(addr(2), b"x").unwrap();
    for (at, to) in [(0, 0xEF), (1, 2)] {
        let mut bad = d.clone();
        bad[at] = to;
        assert_eq!(b.open_datagram(&bad), Err(Rejection::Malformed));
    }
    assert_eq!(
        b.open_datagram(&d[..OVERHEAD - 1]),
        Err(Rejection::Malformed)
    );
    assert_eq!(read_header(&[]), Err(Rejection::Malformed));
}

#[test]
fn a_datagram_opens_only_at_the_address_it_was_sealed_for() {
    let (a, b, c) = pair();
    let other = node(3, key(7, 0xAA), &c);
    let d = a.seal_to(addr(3), b"for node 3").unwrap();
    assert_eq!(b.open_datagram(&d), Err(Rejection::Forged));
    assert_eq!(other.open_datagram(&d), Ok(b"for node 3".to_vec()));
    // The same host on another port is another node.
    let port = a
        .seal_to(SocketAddr::from(([10, 0, 0, 2], 7948)), b"x")
        .unwrap();
    assert_eq!(b.open_datagram(&port), Err(Rejection::Forged));
    // An IPv4 address mapped into IPv6 is the same address.
    let mapped = SocketAddr::from(("::ffff:10.0.0.2".parse::<Ipv6Addr>().unwrap(), 7947));
    let d = a.seal_to(mapped, b"mapped").unwrap();
    assert_eq!(b.open_datagram(&d), Ok(b"mapped".to_vec()));
}

#[test]
fn another_secret_or_an_unknown_key_does_not_open() {
    let c = clock();
    let a = node(1, key(7, 0xAA), &c);
    let b = node(2, key(7, 0xAA), &c);
    let stranger = node(3, key(7, 0xBB), &c);
    let elsewhere = node(4, key(8, 0xAA), &c);
    let d = stranger.seal_to(addr(2), b"x").unwrap();
    assert_eq!(b.open_datagram(&d), Err(Rejection::Forged));
    let d = elsewhere.seal_to(addr(2), b"x").unwrap();
    assert_eq!(b.open_datagram(&d), Err(Rejection::UnknownKey));
    // A sender id taken from a genuine datagram does not help a forger.
    let genuine = a.seal_to(addr(2), b"x").unwrap();
    let mut forged = stranger.seal_to(addr(2), b"y").unwrap();
    forged[6..14].copy_from_slice(&genuine[6..14]);
    assert_eq!(b.open_datagram(&forged), Err(Rejection::Forged));
    assert_eq!(b.open_datagram(&genuine), Ok(b"x".to_vec()));
}

#[test]
fn senders_draw_different_ids() {
    let a = Sealer::new(WireConfig::new(addr(1)), key(1, 1)).unwrap();
    let b = Sealer::new(WireConfig::new(addr(1)), key(1, 1)).unwrap();
    assert_ne!(a.sender(), b.sender());
    assert_eq!(a.config(), &WireConfig::new(addr(1)));
    // On the wall clock a datagram opens at once.
    let other = Sealer::new(WireConfig::new(addr(2)), key(1, 1)).unwrap();
    let d = a.seal_to(addr(2), b"now").unwrap();
    assert_eq!(other.open_datagram(&d), Ok(b"now".to_vec()));
}

#[test]
fn a_sealer_out_of_counters_seals_nothing() {
    let (a, b, _) = pair();
    a.counter.store(u64::MAX - 1, Ordering::Relaxed);
    let last = a.seal_to(addr(2), b"last").unwrap();
    assert_eq!(read_header(&last).unwrap().counter, u64::MAX - 1);
    assert_eq!(a.seal_to(addr(2), b"x"), Err(SealError::Exhausted));
    assert_eq!(Seal::seal(&a, addr(2), b"x"), None);
    assert_eq!(b.open_datagram(&last), Ok(b"last".to_vec()));
    assert_eq!(
        SealError::Exhausted.to_string(),
        "the sealer has used every counter"
    );
}

// ---------------------------------------------------------------------------
// Replay windows

#[test]
fn counters_out_of_order_open_once_each_within_the_window() {
    let (a, b, _) = pair();
    let ds: Vec<_> = (0..300)
        .map(|_| a.seal_to(addr(2), b"x").unwrap())
        .collect();
    for i in (0..300).rev() {
        assert!(b.open_datagram(&ds[i]).is_ok(), "{i}");
    }
    for (i, d) in ds.iter().enumerate() {
        assert_eq!(b.open_datagram(d), Err(Rejection::Replayed), "{i}");
    }
}

#[test]
fn counters_older_than_the_window_are_refused() {
    let (a, b, _) = pair();
    let old = a.seal_to(addr(2), b"old").unwrap();
    let edge = a.seal_to(addr(2), b"edge").unwrap();
    a.counter.store(WINDOW + 1, Ordering::Relaxed);
    let new = a.seal_to(addr(2), b"new").unwrap();
    assert!(b.open_datagram(&new).is_ok());
    // Counter 0 is WINDOW + 1 behind, counter 1 exactly WINDOW.
    assert_eq!(b.open_datagram(&old), Err(Rejection::Replayed));
    assert_eq!(b.open_datagram(&edge), Err(Rejection::Replayed));
    let within = {
        a.counter.store(2, Ordering::Relaxed);
        a.seal_to(addr(2), b"within").unwrap()
    };
    assert!(b.open_datagram(&within).is_ok());
}

#[test]
fn a_jump_far_ahead_clears_the_window() {
    let mut w = Window::default();
    for c in 0..64 {
        w.mark(c);
    }
    w.mark(10_000);
    assert!(!w.fresh(5));
    for c in 10_000 - WINDOW + 1..10_000 {
        assert!(w.fresh(c), "{c}");
    }
    assert!(!w.fresh(10_000));
    assert!(!w.fresh(10_000 - WINDOW));
    // The end of the counter space.
    w.mark(u64::MAX);
    assert!(!w.fresh(u64::MAX));
    assert!(w.fresh(u64::MAX - 1));
    assert!(!w.fresh(u64::MAX - WINDOW));
}

proptest! {
    /// The window answers as a set of every counter seen, limited to
    /// [`WINDOW`] behind the newest.
    #[test]
    fn the_window_matches_a_set_of_what_it_has_seen(
        steps in prop::collection::vec((0u64..3, 0u64..2_000), 1..400),
    ) {
        let mut w = Window::default();
        let mut seen = HashSet::new();
        let mut top: Option<u64> = None;
        let mut base = 0u64;
        for (jump, offset) in steps {
            base += jump * 700;
            let c = base + offset;
            let expect = !seen.contains(&c) && top.is_none_or(|t| c > t || t - c < WINDOW);
            prop_assert_eq!(w.fresh(c), expect, "counter {}", c);
            if expect {
                w.mark(c);
                seen.insert(c);
                top = Some(top.map_or(c, |t| t.max(c)));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Age and restarts

#[test]
fn datagrams_too_old_or_from_the_future_are_stale() {
    let (a, b, c) = pair();
    let old = a.seal_to(addr(2), b"old").unwrap();
    c.advance(30 * SEC);
    let edge = a.seal_to(addr(2), b"edge").unwrap();
    c.advance(MS);
    assert_eq!(b.open_datagram(&old), Err(Rejection::Stale));
    assert!(b.open_datagram(&edge).is_ok());

    // A sender whose clock runs ahead of the receiver's.
    let ahead = Arc::new(ManualClock::new(c.now_ns() + 31 * SEC));
    let fast = node(3, key(7, 0xAA), &ahead);
    let d = fast.seal_to(addr(2), b"future").unwrap();
    assert_eq!(b.open_datagram(&d), Err(Rejection::Stale));
    let near = Arc::new(ManualClock::new(c.now_ns() + 29 * SEC));
    let d = node(4, key(7, 0xAA), &near)
        .seal_to(addr(2), b"near future")
        .unwrap();
    assert!(b.open_datagram(&d).is_ok());
}

#[test]
fn a_restarted_receiver_refuses_what_was_sealed_before_it_started() {
    let c = clock();
    let a = node(1, key(7, 0xAA), &c);
    let first = node(2, key(7, 0xAA), &c);
    let d = a.seal_to(addr(2), b"x").unwrap();
    assert!(first.open_datagram(&d).is_ok());
    c.advance(5 * SEC);
    // The same node again: its windows are empty, but the datagram is
    // older than its start.
    let again = node(2, key(7, 0xAA), &c);
    assert_eq!(again.open_datagram(&d), Err(Rejection::BeforeStart));
    let d = a.seal_to(addr(2), b"y").unwrap();
    assert!(again.open_datagram(&d).is_ok());
}

#[test]
fn a_full_table_drops_only_windows_whose_datagrams_are_all_too_old() {
    let c = clock();
    let config = WireConfig {
        max_senders: 2,
        ..WireConfig::new(addr(9))
    };
    let r = Sealer::with_sender(config, key(7, 0xAA), c.clone(), 9).unwrap();
    let s: Vec<_> = (1..=3).map(|i| node(i, key(7, 0xAA), &c)).collect();
    let from_1 = s[0].seal_to(addr(9), b"1").unwrap();
    assert!(r.open_datagram(&from_1).is_ok());
    c.advance(SEC);
    assert!(
        r.open_datagram(&s[1].seal_to(addr(9), b"2").unwrap())
            .is_ok()
    );
    let crowded = s[2].seal_to(addr(9), b"3").unwrap();
    assert_eq!(r.open_datagram(&crowded), Err(Rejection::Crowded));
    // Known senders still open.
    assert!(
        r.open_datagram(&s[0].seal_to(addr(9), b"1").unwrap())
            .is_ok()
    );
    assert_eq!(r.stats().senders, 2);

    // 31 s after sender 2 was last heard from, sender 1 still within the
    // age, its window goes to make room for sender 3.
    c.advance(30 * SEC);
    assert!(
        r.open_datagram(&s[0].seal_to(addr(9), b"1").unwrap())
            .is_ok()
    );
    c.advance(SEC);
    let late = s[2].seal_to(addr(9), b"3").unwrap();
    assert!(r.open_datagram(&late).is_ok());
    assert_eq!(r.stats().senders, 2);
    // Everything sender 1 sent before is refused by age, not reopened.
    assert_eq!(r.open_datagram(&from_1), Err(Rejection::Stale));
    assert_eq!(r.open_datagram(&late), Err(Rejection::Replayed));
}

// ---------------------------------------------------------------------------
// Keys and rotation

#[test]
fn keys_rotate_without_a_datagram_refused() {
    let c = clock();
    let nodes: Vec<_> = (1..=3).map(|i| node(i, key(1, 0x11), &c)).collect();
    let all_open = |label: &str| {
        for (i, from) in nodes.iter().enumerate() {
            for (j, to) in nodes.iter().enumerate() {
                if i != j {
                    let d = from.seal_to(addr(j as u8 + 1), label.as_bytes()).unwrap();
                    assert_eq!(
                        to.open_datagram(&d),
                        Ok(label.as_bytes().to_vec()),
                        "{label} {i}->{j}"
                    );
                }
            }
        }
    };
    all_open("before");
    // 1. Every node holds key 2; all still seal with key 1.
    for (i, n) in nodes.iter().enumerate() {
        n.add_key(key(2, 0x22)).unwrap();
        all_open(&format!("adding {i}"));
    }
    assert_eq!(nodes[0].key_ids(), vec![1, 2]);
    // 2. One node at a time seals with key 2.
    for (i, n) in nodes.iter().enumerate() {
        n.use_key(2).unwrap();
        assert_eq!(n.current_key(), 2);
        all_open(&format!("using {i}"));
    }
    let under_1 = {
        let old = node(4, key(1, 0x11), &c);
        old.seal_to(addr(1), b"old key").unwrap()
    };
    // 3. Key 1 goes.
    for (i, n) in nodes.iter().enumerate() {
        n.remove_key(1).unwrap();
        all_open(&format!("removing {i}"));
    }
    assert_eq!(nodes[0].key_ids(), vec![2]);
    assert_eq!(nodes[0].open_datagram(&under_1), Err(Rejection::UnknownKey));
    assert_eq!(
        read_header(&nodes[0].seal_to(addr(2), b"x").unwrap())
            .unwrap()
            .key_id,
        2
    );
}

#[test]
fn key_changes_are_checked() {
    let c = clock();
    let n = node(1, key(1, 0x11), &c);
    assert_eq!(n.add_key(key(1, 0x12)), Err(KeyError::Duplicate(1)));
    assert_eq!(n.use_key(9), Err(KeyError::Unknown(9)));
    assert_eq!(n.remove_key(9), Err(KeyError::Unknown(9)));
    assert_eq!(n.remove_key(1), Err(KeyError::InUse(1)));
    for id in 2..=MAX_KEYS as u32 {
        n.add_key(key(id, id as u8)).unwrap();
    }
    assert_eq!(n.add_key(key(99, 0x99)), Err(KeyError::TooMany));
    // The current key keeps its place when one before it goes.
    n.use_key(5).unwrap();
    n.remove_key(2).unwrap();
    assert_eq!(n.current_key(), 5);
    n.remove_key(8).unwrap();
    assert_eq!(n.current_key(), 5);
    assert_eq!(n.key_ids(), vec![1, 3, 4, 5, 6, 7]);
    for e in [
        KeyError::Duplicate(1),
        KeyError::Unknown(1),
        KeyError::InUse(1),
        KeyError::TooMany,
        KeyError::BadSecret,
    ] {
        assert!(!e.to_string().is_empty());
    }
}

#[test]
fn a_key_removed_and_added_again_derives_afresh() {
    let c = clock();
    let a = node(1, key(1, 0x11), &c);
    let b = node(2, key(1, 0x11), &c);
    a.add_key(key(2, 0x22)).unwrap();
    a.use_key(2).unwrap();
    b.add_key(key(2, 0x22)).unwrap();
    // b caches the key it derived for a under key 2.
    assert!(b.open_datagram(&a.seal_to(addr(2), b"x").unwrap()).is_ok());
    b.remove_key(2).unwrap();
    b.add_key(key(2, 0x33)).unwrap();
    // Key 2 now has another secret, so a's datagrams no longer open.
    assert_eq!(
        b.open_datagram(&a.seal_to(addr(2), b"x").unwrap()),
        Err(Rejection::Forged)
    );
}

#[test]
fn keys_read_from_hex_and_never_print_their_secret() {
    let hex = "00112233445566778899aabbccddeeff00112233445566778899AABBCCDDEEFF";
    let k = Key::from_hex(3, hex).unwrap();
    assert_eq!(k.id, 3);
    assert_eq!(k.secret[..4], [0x00, 0x11, 0x22, 0x33]);
    assert_eq!(k.secret[31], 0xFF);
    assert_eq!(
        Key::from_hex(3, &format!(" {hex}\n")).unwrap().secret,
        k.secret
    );
    assert_eq!(
        Key::from_hex(3, &hex[1..]).unwrap_err(),
        KeyError::BadSecret
    );
    assert_eq!(
        Key::from_hex(3, &hex.replace('f', "g")).unwrap_err(),
        KeyError::BadSecret
    );
    assert_eq!(
        Key::from_hex(3, &hex.replacen('0', "/", 1)).unwrap_err(),
        KeyError::BadSecret
    );
    let shown = format!("{k:?}");
    assert!(
        shown.contains("id: 3") && !shown.contains("secret"),
        "{shown}"
    );
    let g = Key::generate(4);
    assert_ne!(g.secret, [0; SECRET_LEN]);
    assert_ne!(g.secret, Key::generate(4).secret);
    let c = clock();
    let n = node(1, g, &c);
    let shown = format!("{n:?}");
    assert!(
        shown.contains("10.0.0.1:7947") && shown.contains("0000000000000001"),
        "{shown}"
    );
}

// ---------------------------------------------------------------------------
// Configuration and counters

#[test]
fn configs_out_of_range_are_refused() {
    let ok = WireConfig::new(addr(1));
    assert_eq!(ok.validate(), Ok(()));
    let cases = [
        (
            WireConfig::new(SocketAddr::from(([0, 0, 0, 0], 7947))),
            WireConfigError::Address(SocketAddr::from(([0, 0, 0, 0], 7947))),
        ),
        (
            WireConfig::new(SocketAddr::from(([10, 0, 0, 1], 0))),
            WireConfigError::Address(SocketAddr::from(([10, 0, 0, 1], 0))),
        ),
        (
            WireConfig {
                max_age: Duration::from_millis(999),
                ..ok.clone()
            },
            WireConfigError::MaxAge(Duration::from_millis(999)),
        ),
        (
            WireConfig {
                max_age: Duration::from_secs(3601),
                ..ok.clone()
            },
            WireConfigError::MaxAge(Duration::from_secs(3601)),
        ),
        (
            WireConfig {
                max_senders: 0,
                ..ok.clone()
            },
            WireConfigError::MaxSenders(0),
        ),
        (
            WireConfig {
                max_senders: 65_537,
                ..ok.clone()
            },
            WireConfigError::MaxSenders(65_537),
        ),
    ];
    for (config, err) in cases {
        assert_eq!(config.validate(), Err(err));
        assert!(!err.to_string().is_empty());
        assert_eq!(Sealer::new(config, key(1, 1)).unwrap_err(), err);
    }
}

#[test]
fn stats_count_each_outcome() {
    let (a, b, c) = pair();
    let d = a.seal_to(addr(2), b"x").unwrap();
    assert!(b.open_datagram(&d).is_ok());
    let _ = b.open_datagram(&d);
    let _ = b.open_datagram(b"junk");
    let mut forged = a.seal_to(addr(2), b"x").unwrap();
    *forged.last_mut().unwrap() ^= 1;
    let _ = b.open_datagram(&forged);
    let _ = b.open_datagram(&node(3, key(8, 1), &c).seal_to(addr(2), b"x").unwrap());
    let old = a.seal_to(addr(2), b"x").unwrap();
    c.advance(31 * SEC);
    let _ = b.open_datagram(&old);
    let early = Arc::new(ManualClock::new(T0 - SEC));
    let _ = b.open_datagram(
        &node(4, key(7, 0xAA), &early)
            .seal_to(addr(2), b"x")
            .unwrap(),
    );
    assert_eq!(
        b.stats(),
        WireStats {
            sealed: 0,
            opened: 1,
            malformed: 1,
            unknown_key: 1,
            stale: 2,
            before_start: 0,
            replayed: 1,
            forged: 1,
            crowded: 0,
            senders: 1,
        }
    );
    assert_eq!(a.stats().sealed, 3);
    // The early sender is 32 s behind b's clock now, so it is stale; one
    // 1 s behind b's start but within the age is refused for the start.
    let r = node(5, key(7, 0xAA), &c);
    let behind = Arc::new(ManualClock::new(c.now_ns() - SEC));
    let _ = r.open_datagram(
        &node(6, key(7, 0xAA), &behind)
            .seal_to(addr(5), b"x")
            .unwrap(),
    );
    assert_eq!(r.stats().before_start, 1);
    for rej in [
        Rejection::Malformed,
        Rejection::UnknownKey,
        Rejection::Stale,
        Rejection::BeforeStart,
        Rejection::Replayed,
        Rejection::Forged,
        Rejection::Crowded,
    ] {
        assert!(!rej.to_string().is_empty());
    }
}

#[test]
fn the_wall_clock_reads_the_unix_time() {
    // After 2020-09-13, before 2100.
    let now = UnixClock.now_ns();
    assert!(
        now > 1_600_000_000 * SEC && now < 4_102_444_800 * SEC,
        "{now}"
    );
}

// ---------------------------------------------------------------------------
// Over the forwarding driver

mod driver {
    use std::sync::atomic::AtomicUsize;

    use tokio::net::UdpSocket;

    use super::*;
    use crate::cluster::forward::{
        Answer, ForwardConfig, ForwardError, ItemRef, MAX_DATAGRAM, ResponderConfig,
        encode_request, spawn,
    };
    use crate::gcra::{Decision, Rate};

    async fn bound() -> (UdpSocket, SocketAddr) {
        let s = UdpSocket::bind("127.0.0.1:0").await.unwrap();
        let a = s.local_addr().unwrap();
        (s, a)
    }

    fn sealer(at: SocketAddr, k: Key) -> Arc<Sealer> {
        Arc::new(Sealer::new(WireConfig::new(at), k).unwrap())
    }

    fn item(k: &str) -> crate::cluster::forward::Item {
        crate::cluster::forward::Item {
            key: k.as_bytes().to_vec(),
            cost: 1,
            rate: Rate::new(1000, SEC, 1000),
        }
    }

    fn allowed() -> Answer {
        Answer::Decided(Decision {
            allowed: true,
            granted: 1,
            remaining: 0,
            retry_after_ns: 0,
        })
    }

    fn quick() -> ForwardConfig {
        ForwardConfig {
            attempt_timeout: Duration::from_millis(20),
            retries: 1,
            ..ForwardConfig::default()
        }
    }

    fn never(_: &ItemRef<'_>) -> Answer {
        unreachable!("this node owns no keys")
    }

    #[tokio::test]
    async fn sealed_decisions_are_answered_and_forged_or_replayed_ones_never_decided() {
        let decided = Arc::new(AtomicUsize::new(0));
        let d = decided.clone();
        let (s, owner_at) = bound().await;
        let owner_seal = sealer(owner_at, key(1, 0x11));
        let owner = spawn(
            s,
            ForwardConfig::default(),
            ResponderConfig::default(),
            owner_seal.clone(),
            move |_: &ItemRef<'_>| {
                d.fetch_add(1, Ordering::Relaxed);
                allowed()
            },
        )
        .unwrap();

        let (s, at) = bound().await;
        let friend = spawn(
            s,
            quick(),
            ResponderConfig::default(),
            sealer(at, key(1, 0x11)),
            never,
        )
        .unwrap();
        assert_eq!(friend.decide(owner_at, item("a")).await, Ok(allowed()));
        assert_eq!(decided.load(Ordering::Relaxed), 1);

        // A node with another secret is never answered.
        let (s, at) = bound().await;
        let stranger = spawn(
            s,
            quick(),
            ResponderConfig::default(),
            sealer(at, key(1, 0x22)),
            never,
        )
        .unwrap();
        assert_eq!(
            stranger.decide(owner_at, item("a")).await,
            Err(ForwardError::TimedOut)
        );
        assert_eq!(decided.load(Ordering::Relaxed), 1);

        // A genuine datagram sent twice is decided once.
        let (raw, raw_at) = bound().await;
        let forger = sealer(raw_at, key(1, 0x11));
        let datagram = forger
            .seal_to(owner_at, &encode_request(1, 0, &[item("b")]))
            .unwrap();
        for _ in 0..3 {
            raw.send_to(&datagram, owner_at).await.unwrap();
        }
        // Its one reply comes back sealed for the sender.
        let mut buf = [0u8; 2048];
        let (n, _) = raw.recv_from(&mut buf).await.unwrap();
        assert!(forger.open_datagram(&buf[..n]).is_ok());
        // A flipped bit is not decided either.
        let mut flipped = forger
            .seal_to(owner_at, &encode_request(2, 0, &[item("c")]))
            .unwrap();
        flipped[HEADER_LEN] ^= 1;
        raw.send_to(&flipped, owner_at).await.unwrap();
        // The friend's next decision is answered after all of them.
        assert_eq!(friend.decide(owner_at, item("d")).await, Ok(allowed()));
        assert_eq!(decided.load(Ordering::Relaxed), 3);
        let st = owner_seal.stats();
        assert_eq!(st.replayed, 2, "{st:?}");
        assert!(st.forged >= 2, "{st:?}");
        stranger.stop().await;
        friend.stop().await;
        owner.stop().await;
    }

    #[tokio::test]
    async fn frames_too_large_to_seal_into_a_datagram_are_refused_up_front() {
        let (s, at) = bound().await;
        let cfg = ForwardConfig {
            max_datagram: MAX_DATAGRAM,
            ..ForwardConfig::default()
        };
        let err = spawn(
            s,
            cfg,
            ResponderConfig::default(),
            sealer(at, key(1, 1)),
            never,
        )
        .unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidInput);
        assert!(
            err.to_string()
                .contains(&(MAX_DATAGRAM - OVERHEAD).to_string()),
            "{err}"
        );
        let (s, at) = bound().await;
        let cfg = ForwardConfig {
            max_datagram: MAX_DATAGRAM - OVERHEAD,
            ..ForwardConfig::default()
        };
        let ok = spawn(
            s,
            cfg,
            ResponderConfig::default(),
            sealer(at, key(1, 1)),
            never,
        )
        .unwrap();
        ok.stop().await;
    }

    /// Seals nothing.
    struct Refuse;

    impl Seal for Refuse {
        fn seal(&self, _: SocketAddr, _: &[u8]) -> Option<Vec<u8>> {
            None
        }

        fn open(&self, _: SocketAddr, d: &[u8]) -> Option<Vec<u8>> {
            Some(d.to_vec())
        }
    }

    #[tokio::test]
    async fn a_frame_that_cannot_be_sealed_is_not_sent() {
        let (peer, peer_at) = bound().await;
        let (s, _) = bound().await;
        let f = spawn(
            s,
            quick(),
            ResponderConfig::default(),
            Arc::new(Refuse),
            never,
        )
        .unwrap();
        assert_eq!(
            f.decide(peer_at, item("a")).await,
            Err(ForwardError::TimedOut)
        );
        let mut buf = [0u8; 64];
        assert!(peer.try_recv_from(&mut buf).is_err());
        f.stop().await;
    }
}
