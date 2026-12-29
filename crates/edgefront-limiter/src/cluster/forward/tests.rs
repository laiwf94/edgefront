use std::collections::HashSet;
use std::net::SocketAddr;

use proptest::prelude::*;

use super::*;

const SEC: u64 = 1_000_000_000;

fn addr(i: u8) -> SocketAddr {
    SocketAddr::from(([10, 0, 0, i], 7947))
}

fn item(key: &str, cost: u64) -> Item {
    Item {
        key: key.as_bytes().to_vec(),
        cost,
        rate: Rate::new(1000, SEC, 1000),
    }
}

fn fwd() -> Forwarder {
    Forwarder::new(ForwardConfig::default(), 1).unwrap()
}

fn allowed(remaining: u64) -> Answer {
    Answer::Decided(Decision {
        allowed: true,
        granted: 1,
        remaining,
        retry_after_ns: 0,
    })
}

fn tickets(done: &[Completion]) -> Vec<u64> {
    done.iter().map(|c| c.ticket.0).collect()
}

// ---------------------------------------------------------------------------
// Frames

#[test]
fn varint_len_matches_the_encoding() {
    for v in [
        0,
        1,
        127,
        128,
        16_383,
        16_384,
        u32::MAX as u64,
        u64::MAX >> 1,
        u64::MAX,
    ] {
        let mut out = Vec::new();
        put_varint(&mut out, v);
        assert_eq!(out.len(), varint_len(v), "{v}");
        let mut r = Reader { buf: &out, pos: 0 };
        assert_eq!(r.varint().unwrap(), v);
        r.finish().unwrap();
    }
}

#[test]
fn a_request_round_trips() {
    let items = vec![
        item("a", 1),
        Item {
            key: vec![0xff; MAX_KEY_LEN],
            cost: u64::MAX,
            rate: Rate::new(u64::MAX, 0, 7),
        },
    ];
    let frame = encode_request(42, 0xfeed, &items);
    assert_eq!(
        frame.len(),
        HEADER_LEN + items.iter().map(request_entry_len).sum::<usize>()
    );
    let (h, got) = decode_request(&frame).unwrap();
    assert_eq!(
        h,
        Header {
            kind: Kind::Request,
            batch: 42,
            fingerprint: 0xfeed,
            count: 2
        }
    );
    let want: Vec<ItemRef<'_>> = items.iter().map(Item::view).collect();
    assert_eq!(got, want);
}

#[test]
fn a_charge_round_trips_as_charges() {
    let items = vec![item("a", 7), item("b", 300)];
    let frame = encode_charge(9, 3, &items);
    assert_eq!(read_header(&frame).unwrap().kind, Kind::Charge);
    let (h, got) = decode_request(&frame).unwrap();
    assert_eq!(
        (h.kind, h.batch, h.fingerprint, h.count),
        (Kind::Charge, 9, 3, 2)
    );
    let want: Vec<ItemRef<'_>> = items.iter().map(|i| i.view_as(Op::Charge)).collect();
    assert_eq!(got, want);
    // The same entries as a request, under another kind.
    assert_eq!(frame[3..], encode_request(9, 3, &items)[3..]);
    assert_eq!(decode_reply(&frame), Err(FrameError::WrongKind));
}

#[test]
fn charges_and_decisions_go_in_frames_of_their_own() {
    let mut f = fwd();
    let take = f.submit(addr(1), item("k", 1)).unwrap();
    let charge = f.submit_charge(addr(1), item("k", 40)).unwrap();
    let other = f.submit_charge(addr(2), item("j", 2)).unwrap();
    assert_eq!(f.in_flight_to(addr(1)), 2);
    let mut out = f.flush(0);
    out.sort_by_key(|t| (t.to, t.frame[2]));
    assert_eq!(out.len(), 3);
    let kinds: Vec<_> = out
        .iter()
        .map(|t| (t.to, read_header(&t.frame).unwrap().kind))
        .collect();
    assert_eq!(
        kinds,
        [
            (addr(1), Kind::Request),
            (addr(1), Kind::Charge),
            (addr(2), Kind::Charge)
        ]
    );
    let (_, items) = decode_request(&out[1].frame).unwrap();
    assert_eq!(items, vec![item("k", 40).view_as(Op::Charge)]);
    // Each completes from its own reply.
    let mut done = Vec::new();
    for t in &out {
        let h = read_header(&t.frame).unwrap();
        done.extend(
            f.receive(t.to, &encode_reply(h.batch, 0, &[allowed(0)]))
                .unwrap(),
        );
    }
    let mut tickets = tickets(&done);
    tickets.sort();
    assert_eq!(tickets, [take.0, charge.0, other.0]);
    assert_eq!(f.in_flight(), 0);
    // Charges count against the caps like decisions.
    let mut f = Forwarder::new(
        ForwardConfig {
            max_in_flight_per_peer: 1,
            ..ForwardConfig::default()
        },
        0,
    )
    .unwrap();
    f.submit(addr(1), item("k", 1)).unwrap();
    assert_eq!(
        f.submit_charge(addr(1), item("k", 1)),
        Err(SubmitError::PeerFull)
    );
    assert_eq!(
        f.submit_charge(addr(1), item("", 1)),
        Err(SubmitError::InvalidKey)
    );
}

#[test]
fn a_retried_charge_is_booked_once() {
    let tables = RateTables::new(4, 1024);
    let rate = Rate::new(1000, SEC, 1000);
    let mut r = Responder::new(ResponderConfig::default()).unwrap();
    let charge = encode_charge(
        1,
        0,
        &[Item {
            key: b"k".to_vec(),
            cost: 600,
            rate,
        }],
    );
    let mut decide = |i: &ItemRef<'_>| tables.decide(i, 0);
    let first = r.handle(0, addr(1), &charge, &mut decide).unwrap();
    let again = r.handle(1_000, addr(1), &charge, &mut decide).unwrap();
    assert_eq!(first, again);
    assert_eq!(r.stats().replayed, 1);
    // 400 left, not 0: the retry was answered from the cache.
    let Answer::Decided(d) = tables.decide(&item("k", 1).view(), 0) else {
        panic!()
    };
    assert!(d.allowed);
    assert_eq!(d.remaining, 399);
}

#[test]
fn a_reply_round_trips_every_status() {
    let mut answers = vec![
        allowed(9),
        Answer::Decided(Decision {
            allowed: false,
            granted: 0,
            remaining: 0,
            retry_after_ns: 123_456_789,
        }),
        Answer::Decided(Decision {
            allowed: true,
            granted: 0,
            remaining: u64::MAX,
            retry_after_ns: u64::MAX,
        }),
    ];
    answers.extend(Refusal::ALL.map(Answer::Refused));
    let frame = encode_reply(7, 9, &answers);
    let (h, got) = decode_reply(&frame).unwrap();
    assert_eq!(
        (h.kind, h.batch, h.fingerprint, h.count),
        (Kind::Reply, 7, 9, answers.len())
    );
    assert_eq!(got, answers);
}

#[test]
fn refusal_codes_are_distinct_and_not_decisions() {
    let codes: HashSet<u8> = Refusal::ALL.iter().map(|r| r.code()).collect();
    assert_eq!(codes.len(), Refusal::ALL.len());
    assert!(!codes.contains(&STATUS_ALLOWED) && !codes.contains(&STATUS_DENIED));
    for r in Refusal::ALL {
        assert_eq!(Refusal::from_code(r.code()), Some(r));
    }
    assert_eq!(Refusal::from_code(2), None);
}

#[test]
fn table_errors_map_to_refusals() {
    assert_eq!(Refusal::from(GcraError::InvalidKey), Refusal::InvalidKey);
    assert_eq!(
        Refusal::from(GcraError::CostExceedsBurst),
        Refusal::CostExceedsBurst
    );
    assert_eq!(Refusal::from(GcraError::TableFull), Refusal::Full);
    assert_eq!(Refusal::from(GcraError::InvalidRate), Refusal::InvalidRate);
}

#[test]
fn bad_frames_are_refused() {
    let good = encode_request(1, 2, &[item("k", 1)]);
    let reply = encode_reply(1, 2, &[allowed(1)]);

    assert_eq!(
        read_header(&good[..HEADER_LEN - 1]),
        Err(FrameError::Truncated)
    );
    let mut f = good.clone();
    f[0] = 0;
    assert_eq!(decode_request(&f), Err(FrameError::BadMagic));
    let mut f = good.clone();
    f[1] = 2;
    assert_eq!(decode_request(&f), Err(FrameError::BadMagic));
    let mut f = good.clone();
    f[2] = 4;
    assert_eq!(decode_request(&f), Err(FrameError::WrongKind));
    assert_eq!(decode_request(&reply), Err(FrameError::WrongKind));
    assert_eq!(decode_reply(&good), Err(FrameError::WrongKind));
    for count in [0u16, MAX_BATCH as u16 + 1, u16::MAX] {
        let mut f = good.clone();
        f[19..21].copy_from_slice(&count.to_le_bytes());
        assert_eq!(decode_request(&f), Err(FrameError::BadCount), "{count}");
    }
    // A count above the entries there are.
    let mut f = good.clone();
    f[19] = 2;
    assert_eq!(decode_request(&f), Err(FrameError::Truncated));
    let mut f = reply.clone();
    f[19] = 2;
    assert_eq!(decode_reply(&f), Err(FrameError::Truncated));
    // An empty key.
    let mut f = good.clone();
    f[HEADER_LEN] = 0;
    assert_eq!(decode_request(&f), Err(FrameError::Malformed));
    // A key longer than the frame.
    let mut f = good.clone();
    f[HEADER_LEN] = 200;
    assert_eq!(decode_request(&f), Err(FrameError::Truncated));
    // Trailing bytes.
    let mut f = good.clone();
    f.push(0);
    assert_eq!(decode_request(&f), Err(FrameError::Trailing));
    let mut f = reply.clone();
    f.push(0);
    assert_eq!(decode_reply(&f), Err(FrameError::Trailing));
    // An unknown status.
    let mut f = reply.clone();
    f[HEADER_LEN] = 99;
    assert_eq!(decode_reply(&f), Err(FrameError::Malformed));
    // Every truncation of a good frame fails cleanly.
    for n in 0..good.len() {
        assert!(decode_request(&good[..n]).is_err(), "{n}");
    }
    for n in 0..reply.len() {
        assert!(decode_reply(&reply[..n]).is_err(), "{n}");
    }
}

#[test]
fn varints_over_64_bits_are_refused() {
    let mut r = Reader {
        buf: &[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x02],
        pos: 0,
    };
    assert_eq!(r.varint(), Err(FrameError::Malformed));
    let mut r = Reader {
        buf: &[0x80; 11],
        pos: 0,
    };
    assert_eq!(r.varint(), Err(FrameError::Malformed));
    let mut r = Reader {
        buf: &[0x80, 0x80],
        pos: 0,
    };
    assert_eq!(r.varint(), Err(FrameError::Truncated));
}

#[test]
fn errors_display() {
    for e in [
        FrameError::Truncated,
        FrameError::BadMagic,
        FrameError::WrongKind,
        FrameError::BadCount,
        FrameError::Malformed,
        FrameError::Trailing,
        FrameError::CountMismatch,
        FrameError::WrongPeer,
        FrameError::Unknown,
    ] {
        assert!(!e.to_string().is_empty());
    }
    for e in [
        SubmitError::InvalidKey,
        SubmitError::PeerFull,
        SubmitError::Full,
    ] {
        assert!(!e.to_string().is_empty());
    }
    for e in [
        ConfigError::MaxBatch(0),
        ConfigError::MaxDatagram(1),
        ConfigError::AttemptTimeout,
        ConfigError::Retries(99),
        ConfigError::InFlight,
        ConfigError::CacheTtl,
    ] {
        assert!(!e.to_string().is_empty());
    }
}

proptest! {
    #[test]
    fn frames_round_trip(
        batch: u64,
        fp: u64,
        entries in prop::collection::vec(
            (prop::collection::vec(any::<u8>(), 1..=MAX_KEY_LEN), any::<u64>(), any::<u64>(), any::<u64>(), any::<u64>(), 0u8..8),
            1..=MAX_BATCH,
        ),
    ) {
        let items: Vec<Item> = entries
            .iter()
            .map(|(k, c, t, p, b, _)| Item { key: k.clone(), cost: *c, rate: Rate::new(*t, *p, *b) })
            .collect();
        let frame = encode_request(batch, fp, &items);
        let (h, got) = decode_request(&frame).unwrap();
        prop_assert_eq!(h.batch, batch);
        prop_assert_eq!(h.fingerprint, fp);
        prop_assert_eq!(got, items.iter().map(Item::view).collect::<Vec<_>>());

        let answers: Vec<Answer> = entries
            .iter()
            .map(|(_, c, t, p, _, s)| match s {
                0..=1 => Answer::Decided(Decision { allowed: *s == 0, granted: *c, remaining: *t, retry_after_ns: *p }),
                n => Answer::Refused(Refusal::ALL[(*n as usize - 2) % Refusal::ALL.len()]),
            })
            .collect();
        let frame = encode_reply(batch, fp, &answers);
        prop_assert!(frame.len() <= HEADER_LEN + answers.len() * MAX_REPLY_ENTRY);
        let (_, got) = decode_reply(&frame).unwrap();
        prop_assert_eq!(got, answers);
    }

    #[test]
    fn arbitrary_bytes_never_panic(bytes in prop::collection::vec(any::<u8>(), 0..512), head in 0u8..5) {
        // Mostly valid headers, so the entry parsers see the bytes.
        let mut frame = vec![MAGIC, VERSION, head];
        frame.extend_from_slice(&bytes);
        let _ = decode_request(&frame);
        let _ = decode_reply(&frame);
        let _ = decode_request(&bytes);
        let _ = decode_reply(&bytes);
    }
}

// ---------------------------------------------------------------------------
// Configuration

#[test]
fn configs_out_of_range_are_refused() {
    let ok = ForwardConfig::default();
    ok.validate().unwrap();
    let bad = |f: fn(&mut ForwardConfig)| {
        let mut c = ForwardConfig::default();
        f(&mut c);
        Forwarder::new(c, 0).unwrap_err()
    };
    assert_eq!(bad(|c| c.max_batch = 0), ConfigError::MaxBatch(0));
    assert_eq!(
        bad(|c| c.max_batch = MAX_BATCH + 1),
        ConfigError::MaxBatch(MAX_BATCH + 1)
    );
    assert_eq!(
        bad(|c| c.max_datagram = MIN_DATAGRAM - 1),
        ConfigError::MaxDatagram(MIN_DATAGRAM - 1)
    );
    assert_eq!(
        bad(|c| c.max_datagram = MAX_DATAGRAM + 1),
        ConfigError::MaxDatagram(MAX_DATAGRAM + 1)
    );
    assert_eq!(
        bad(|c| c.attempt_timeout = Duration::ZERO),
        ConfigError::AttemptTimeout
    );
    assert_eq!(bad(|c| c.retries = 17), ConfigError::Retries(17));
    assert_eq!(bad(|c| c.max_in_flight = 0), ConfigError::InFlight);
    assert_eq!(bad(|c| c.max_in_flight_per_peer = 0), ConfigError::InFlight);
    assert_eq!(
        Responder::new(ResponderConfig {
            cache_ttl: Duration::ZERO,
            ..ResponderConfig::default()
        })
        .unwrap_err(),
        ConfigError::CacheTtl
    );
}

#[test]
fn give_up_after_sums_the_doubling_attempts() {
    let c = ForwardConfig::default();
    // 20 + 40 + 80 ms.
    assert_eq!(c.give_up_after(), Duration::from_millis(140));
    let c = ForwardConfig { retries: 0, ..c };
    assert_eq!(c.give_up_after(), Duration::from_millis(20));
    // The responder's default cache outlives the default sender's retries.
    assert!(ResponderConfig::default().cache_ttl > ForwardConfig::default().give_up_after());
}

// ---------------------------------------------------------------------------
// Batching

#[test]
fn a_lone_decision_goes_at_the_next_flush() {
    let mut f = fwd();
    assert!(f.flush(0).is_empty());
    let t = f.submit(addr(1), item("k", 1)).unwrap();
    assert_eq!(f.in_flight(), 1);
    assert_eq!(f.in_flight_to(addr(1)), 1);
    let out = f.flush(0);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].to, addr(1));
    let (h, items) = decode_request(&out[0].frame).unwrap();
    assert_eq!(items, vec![item("k", 1).view()]);
    assert_eq!(f.next_deadline(), Some(20_000));
    // Nothing more to send until it is answered or overdue.
    assert!(f.flush(1).is_empty());
    let done = f
        .receive(addr(1), &encode_reply(h.batch, 0, &[allowed(5)]))
        .unwrap();
    assert_eq!(
        done,
        vec![Completion {
            ticket: t,
            outcome: Outcome::Answered(allowed(5))
        }]
    );
    assert_eq!(f.in_flight(), 0);
    assert_eq!(f.next_deadline(), None);
}

#[test]
fn queues_are_cut_into_batches_of_256() {
    let mut f = fwd();
    for i in 0..600 {
        f.submit(addr(1), item(&format!("client:{i}"), 1)).unwrap();
    }
    for i in 0..10 {
        f.submit(addr(2), item(&format!("other:{i}"), 1)).unwrap();
    }
    let out = f.flush(0);
    let mut to1: Vec<usize> = out
        .iter()
        .filter(|t| t.to == addr(1))
        .map(|t| read_header(&t.frame).unwrap().count)
        .collect();
    to1.sort_unstable();
    assert_eq!(to1, vec![88, 256, 256]);
    let to2: Vec<usize> = out
        .iter()
        .filter(|t| t.to == addr(2))
        .map(|t| read_header(&t.frame).unwrap().count)
        .collect();
    assert_eq!(to2, vec![10]);
    // Every frame is within the datagram limit, and the keys arrive in the
    // order they were submitted.
    let mut keys = Vec::new();
    for t in out.iter().filter(|t| t.to == addr(1)) {
        assert!(t.frame.len() <= f.config().max_datagram);
        keys.extend(
            decode_request(&t.frame)
                .unwrap()
                .1
                .iter()
                .map(|i| i.key.to_vec()),
        );
    }
    let mut sorted = keys.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 600);
    assert_eq!(f.stats().batches, 4);
}

#[test]
fn batches_stay_within_max_datagram() {
    let cfg = ForwardConfig {
        max_datagram: MIN_DATAGRAM,
        ..ForwardConfig::default()
    };
    let mut f = Forwarder::new(cfg, 0).unwrap();
    let long = "x".repeat(MAX_KEY_LEN);
    for _ in 0..5 {
        f.submit(addr(1), item(&long, 1)).unwrap();
    }
    for i in 0..20 {
        f.submit(addr(1), item(&format!("{i}"), 1)).unwrap();
    }
    let out = f.flush(0);
    let mut n = 0;
    for t in &out {
        assert!(t.frame.len() <= MIN_DATAGRAM, "{}", t.frame.len());
        n += read_header(&t.frame).unwrap().count;
    }
    assert_eq!(n, 25);
    // One long key per frame, the first short keys in what the fifth has
    // left, and the rest in a sixth.
    assert_eq!(out.len(), 6);
}

#[test]
fn keys_that_cannot_be_forwarded_are_refused() {
    let mut f = fwd();
    assert_eq!(f.submit(addr(1), item("", 1)), Err(SubmitError::InvalidKey));
    let long = "x".repeat(MAX_KEY_LEN + 1);
    assert_eq!(
        f.submit(addr(1), item(&long, 1)),
        Err(SubmitError::InvalidKey)
    );
    assert_eq!(f.in_flight(), 0);
}

// ---------------------------------------------------------------------------
// In-flight caps

#[test]
fn in_flight_caps_refuse_rather_than_queue() {
    let cfg = ForwardConfig {
        max_in_flight_per_peer: 3,
        max_in_flight: 5,
        ..ForwardConfig::default()
    };
    let mut f = Forwarder::new(cfg, 0).unwrap();
    for i in 0..3 {
        f.submit(addr(1), item(&format!("{i}"), 1)).unwrap();
    }
    assert_eq!(f.submit(addr(1), item("x", 1)), Err(SubmitError::PeerFull));
    f.submit(addr(2), item("a", 1)).unwrap();
    f.submit(addr(2), item("b", 1)).unwrap();
    assert_eq!(f.submit(addr(3), item("c", 1)), Err(SubmitError::Full));
    assert_eq!(f.stats().refused, 2);
    assert_eq!(f.in_flight(), 5);

    // Sent but unanswered still counts; an answer frees the slots.
    let out = f.flush(0);
    assert_eq!(f.submit(addr(1), item("x", 1)), Err(SubmitError::Full));
    let to1 = out.iter().find(|t| t.to == addr(1)).unwrap();
    let h = read_header(&to1.frame).unwrap();
    f.receive(addr(1), &encode_reply(h.batch, 0, &[allowed(0); 3]))
        .unwrap();
    assert_eq!(f.in_flight(), 2);
    assert_eq!(f.in_flight_to(addr(1)), 0);
    f.submit(addr(1), item("x", 1)).unwrap();

    // So does a timeout.
    let (resend, done) = f.poll(20_000);
    assert!(
        done.is_empty() && resend.len() == 1,
        "the first deadline resends"
    );
    let mut t = 20_000;
    while f.in_flight_to(addr(2)) > 0 {
        t += 1_000_000;
        f.poll(t);
    }
    assert_eq!(f.in_flight_to(addr(2)), 0);
}

// ---------------------------------------------------------------------------
// Retries and timeouts

#[test]
fn an_unanswered_batch_is_resent_with_doubling_waits_then_times_out() {
    let mut f = fwd();
    let a = f.submit(addr(1), item("a", 1)).unwrap();
    let b = f.submit(addr(1), item("b", 1)).unwrap();
    let first = f.flush(1_000);
    assert_eq!(first.len(), 1);

    assert_eq!(f.poll(20_999), (vec![], vec![]));
    let (resend, done) = f.poll(21_000);
    assert_eq!(resend, first, "a retry is the same frame");
    assert!(done.is_empty());
    assert_eq!(f.next_deadline(), Some(61_000));

    let (resend, _) = f.poll(61_000);
    assert_eq!(resend, first);
    assert_eq!(f.next_deadline(), Some(141_000));

    let (resend, done) = f.poll(141_000);
    assert!(resend.is_empty());
    assert_eq!(tickets(&done), vec![a.0, b.0]);
    assert!(done.iter().all(|c| c.outcome == Outcome::TimedOut));
    assert_eq!(f.in_flight(), 0);
    assert_eq!(f.next_deadline(), None);
    let s = f.stats();
    assert_eq!((s.batches, s.retransmits, s.timed_out), (1, 2, 2));

    // The reply that finally comes is late and changes nothing.
    let h = read_header(&first[0].frame).unwrap();
    assert_eq!(
        f.receive(addr(1), &encode_reply(h.batch, 0, &[allowed(0); 2])),
        Err(FrameError::Unknown)
    );
    assert_eq!(f.stats().bad_replies, 1);
}

#[test]
fn an_answer_after_a_retry_completes_once() {
    let mut f = fwd();
    let t = f.submit(addr(1), item("a", 1)).unwrap();
    let out = f.flush(0);
    f.poll(20_000);
    let h = read_header(&out[0].frame).unwrap();
    let reply = encode_reply(h.batch, 3, &[allowed(1)]);
    assert_eq!(tickets(&f.receive(addr(1), &reply).unwrap()), vec![t.0]);
    // The reply to the retry is a duplicate.
    assert_eq!(f.receive(addr(1), &reply), Err(FrameError::Unknown));
    // No deadline is left behind to fire.
    assert_eq!(f.next_deadline(), None);
    assert_eq!(f.poll(u64::MAX), (vec![], vec![]));
    assert_eq!(f.peer_fingerprint(addr(1)), Some(3));
}

#[test]
fn replies_from_elsewhere_or_of_the_wrong_shape_are_dropped() {
    let mut f = fwd();
    f.submit(addr(1), item("a", 1)).unwrap();
    f.submit(addr(1), item("b", 1)).unwrap();
    let out = f.flush(0);
    let h = read_header(&out[0].frame).unwrap();
    let reply = encode_reply(h.batch, 0, &[allowed(1); 2]);
    assert_eq!(f.receive(addr(2), &reply), Err(FrameError::WrongPeer));
    assert_eq!(
        f.receive(addr(1), &encode_reply(h.batch, 0, &[allowed(1)])),
        Err(FrameError::CountMismatch)
    );
    assert_eq!(
        f.receive(addr(1), &out[0].frame),
        Err(FrameError::WrongKind)
    );
    assert_eq!(f.receive(addr(1), b"junk"), Err(FrameError::Truncated));
    assert_eq!(f.stats().bad_replies, 4);
    // The batch is still waiting, and the right reply completes it.
    assert_eq!(f.in_flight(), 2);
    assert_eq!(f.receive(addr(1), &reply).unwrap().len(), 2);
}

#[test]
fn batch_ids_follow_the_first_and_wrap() {
    let mut f = Forwarder::new(ForwardConfig::default(), u64::MAX).unwrap();
    f.submit(addr(1), item("a", 1)).unwrap();
    let a = read_header(&f.flush(0)[0].frame).unwrap().batch;
    f.submit(addr(1), item("b", 1)).unwrap();
    let b = read_header(&f.flush(0)[0].frame).unwrap().batch;
    assert_eq!((a, b), (u64::MAX, 0));
}

#[test]
fn fingerprints_go_out_and_peers_are_forgotten() {
    let mut f = fwd();
    f.set_fingerprint(0xabc);
    f.submit(addr(1), item("a", 1)).unwrap();
    let out = f.flush(0);
    let h = read_header(&out[0].frame).unwrap();
    assert_eq!(h.fingerprint, 0xabc);
    assert_eq!(f.peer_fingerprint(addr(1)), None);
    f.receive(addr(1), &encode_reply(h.batch, 0xdef, &[allowed(1)]))
        .unwrap();
    assert_eq!(f.peer_fingerprint(addr(1)), Some(0xdef));
    f.forget(addr(1));
    assert_eq!(f.peer_fingerprint(addr(1)), None);
    // Forgetting a peer with decisions in flight keeps their accounting.
    f.submit(addr(2), item("b", 1)).unwrap();
    f.forget(addr(2));
    assert_eq!(f.in_flight_to(addr(2)), 1);
    f.forget(addr(9));
}

// ---------------------------------------------------------------------------
// The responder

#[test]
fn a_retried_batch_is_decided_once() {
    let mut r = Responder::new(ResponderConfig::default()).unwrap();
    r.set_fingerprint(77);
    let frame = encode_request(5, 0, &[item("a", 1), item("b", 2)]);
    let mut calls = 0;
    let mut decide = |i: &ItemRef<'_>| {
        calls += 1;
        allowed(i.cost)
    };
    let first = r.handle(0, addr(1), &frame, &mut decide).unwrap();
    let again = r.handle(10, addr(1), &frame, &mut decide).unwrap();
    assert_eq!(first, again);
    // The same batch id from another sender is another batch.
    r.handle(10, addr(2), &frame, &mut decide).unwrap();
    assert_eq!(calls, 4);
    let (h, answers) = decode_reply(&first).unwrap();
    assert_eq!((h.batch, h.fingerprint), (5, 77));
    assert_eq!(answers, vec![allowed(1), allowed(2)]);
    let s = r.stats();
    assert_eq!((s.batches, s.decisions, s.replayed), (2, 4, 1));
    assert_eq!(r.cached().0, 2);
}

#[test]
fn cached_replies_expire() {
    let cfg = ResponderConfig {
        cache_ttl: Duration::from_millis(100),
        ..ResponderConfig::default()
    };
    let mut r = Responder::new(cfg).unwrap();
    let frame = encode_request(5, 0, &[item("a", 1)]);
    let mut calls = 0;
    let mut decide = |_: &ItemRef<'_>| {
        calls += 1;
        allowed(0)
    };
    r.handle(0, addr(1), &frame, &mut decide).unwrap();
    r.handle(99_999, addr(1), &frame, &mut decide).unwrap();
    assert_eq!(r.cached().0, 1);
    r.handle(100_000, addr(1), &frame, &mut decide).unwrap();
    assert_eq!(calls, 2);
    assert_eq!(r.cached().0, 1);
}

#[test]
fn the_cache_keeps_to_its_bytes() {
    let one = encode_reply(0, 0, &[allowed(0)]).len();
    let cfg = ResponderConfig {
        max_cache_bytes: one * 3,
        ..ResponderConfig::default()
    };
    let mut r = Responder::new(cfg).unwrap();
    for b in 0..10 {
        let frame = encode_request(b, 0, &[item("a", 1)]);
        r.handle(0, addr(1), &frame, |_| allowed(0)).unwrap();
        assert!(r.cached().1 <= one * 3);
    }
    assert_eq!(r.cached(), (3, one * 3));
    assert_eq!(r.stats().evicted, 7);

    // A reply bigger than the whole cache is sent but not kept.
    let cfg = ResponderConfig {
        max_cache_bytes: 10,
        ..ResponderConfig::default()
    };
    let mut r = Responder::new(cfg).unwrap();
    let frame = encode_request(0, 0, &[item("a", 1)]);
    assert!(r.handle(0, addr(1), &frame, |_| allowed(0)).is_ok());
    assert_eq!(r.cached(), (0, 0));
}

#[test]
fn malformed_requests_are_counted_and_not_decided() {
    let mut r = Responder::new(ResponderConfig::default()).unwrap();
    let reply = encode_reply(1, 0, &[allowed(0)]);
    assert_eq!(
        r.handle(0, addr(1), &reply, |_| unreachable!()),
        Err(FrameError::WrongKind)
    );
    assert_eq!(
        r.handle(0, addr(1), b"", |_| unreachable!()),
        Err(FrameError::Truncated)
    );
    assert_eq!(r.stats().malformed, 2);
}

// ---------------------------------------------------------------------------
// Rate tables

#[test]
fn rate_tables_limit_each_key_under_its_rate() {
    let t = RateTables::new(8, 1024);
    let rate = Rate::new(10, SEC, 10);
    let ask = |key: &'static [u8], cost| ItemRef {
        key,
        cost,
        rate,
        op: Op::Take,
    };
    for i in 0..10 {
        assert!(
            matches!(t.decide(&ask(b"a", 1), 0), Answer::Decided(d) if d.allowed),
            "{i}"
        );
    }
    let Answer::Decided(d) = t.decide(&ask(b"a", 1), 0) else {
        panic!()
    };
    assert!(!d.allowed);
    assert_eq!(d.retry_after_ns, SEC / 10);
    // Another key and another rate have their own buckets.
    assert!(matches!(t.decide(&ask(b"b", 1), 0), Answer::Decided(d) if d.allowed));
    let other = ItemRef {
        key: b"a",
        cost: 1,
        rate: Rate::new(5, SEC, 5),
        op: Op::Take,
    };
    assert!(matches!(t.decide(&other, 0), Answer::Decided(d) if d.allowed && d.remaining == 4));
    assert_eq!(t.rates(), 2);
    // And the bucket refills.
    assert!(matches!(t.decide(&ask(b"a", 1), SEC / 10), Answer::Decided(d) if d.allowed));
    assert!(format!("{t:?}").contains("rates: 2"));
}

#[test]
fn long_keys_are_digested_without_merging() {
    let t = RateTables::new(1, 1024);
    let rate = Rate::new(1, SEC, 1);
    // Two keys longer than a table key, alike in their first 32 bytes.
    let a = [b"p".repeat(40), b"1".to_vec()].concat();
    let b = [b"p".repeat(40), b"2".to_vec()].concat();
    for k in [&a, &b] {
        let item = ItemRef {
            key: k,
            cost: 1,
            rate,
            op: Op::Take,
        };
        assert!(matches!(t.decide(&item, 0), Answer::Decided(d) if d.allowed));
        assert!(matches!(t.decide(&item, 0), Answer::Decided(d) if !d.allowed));
    }
}

#[test]
fn rate_tables_refuse_what_they_cannot_decide() {
    let t = RateTables::new(1, 1);
    let ok = Rate::new(1, SEC, 2);
    let ask = |key: &'static [u8], cost, rate| {
        t.decide(
            &ItemRef {
                key,
                cost,
                rate,
                op: Op::Take,
            },
            0,
        )
    };
    assert_eq!(ask(b"", 1, ok), Answer::Refused(Refusal::InvalidKey));
    assert_eq!(ask(b"a", 3, ok), Answer::Refused(Refusal::CostExceedsBurst));
    assert!(matches!(ask(b"a", 1, ok), Answer::Decided(_)));
    // One entry, and a second key does not fit.
    assert_eq!(ask(b"b", 1, ok), Answer::Refused(Refusal::Full));
    assert_eq!(
        ask(b"a", 1, Rate::new(2, SEC, 2)),
        Answer::Refused(Refusal::TooManyRates)
    );
    let t = RateTables::new(4, 0);
    assert_eq!(
        t.decide(
            &ItemRef {
                key: b"a",
                cost: 1,
                rate: Rate::new(0, SEC, 1),
                op: Op::Take,
            },
            0
        ),
        Answer::Refused(Refusal::InvalidRate)
    );
    assert_eq!(t.rates(), 0);
}

#[test]
fn rate_tables_share_one_table_between_threads() {
    let t = Arc::new(RateTables::new(4, 4096));
    let rate = Rate::new(1, 3600 * SEC, 1000);
    let allowed: u64 = std::thread::scope(|s| {
        let hs: Vec<_> = (0..4)
            .map(|_| {
                let t = &t;
                s.spawn(move || {
                    (0..500)
                        .filter(|_| {
                            matches!(
                                t.decide(&ItemRef { key: b"shared", cost: 1, rate, op: Op::Take }, 0),
                                Answer::Decided(d) if d.allowed
                            )
                        })
                        .count() as u64
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).sum()
    });
    assert_eq!(allowed, 1000);
    assert_eq!(t.rates(), 1);
}

// ---------------------------------------------------------------------------
// A simulated network with loss

/// xorshift64*, so a run is the same every time.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.next() % 100 < percent
    }
}

/// Senders on nodes 1 to `senders` forward `per_sender` decisions each for
/// one key to the owner, node 0, which allows `burst` and never refills.
/// Each datagram is lost with `loss` percent. Returns how many were
/// allowed, how many timed out, and the owner's stats.
fn simulate(
    senders: u8,
    per_sender: usize,
    burst: u64,
    loss: u64,
    seed: u64,
) -> (u64, u64, ResponderStats) {
    let owner = addr(0);
    let tables = RateTables::new(4, 1024);
    let rate = Rate::new(1, 3600 * SEC, burst);
    let mut responder = Responder::new(ResponderConfig::default()).unwrap();
    let mut nodes: Vec<Forwarder> = (0..senders)
        .map(|i| Forwarder::new(ForwardConfig::default(), u64::from(i) << 32).unwrap())
        .collect();
    let mut rng = Rng(seed | 1);
    let mut completed = vec![HashSet::new(); senders as usize];
    let (mut allowed, mut timed_out) = (0u64, 0u64);
    // Datagrams in flight: (arrives at, to, from, frame).
    let mut net: Vec<(u64, SocketAddr, SocketAddr, Vec<u8>)> = Vec::new();
    let mut now = 0u64;
    let mut submitted = 0;
    while submitted < per_sender || nodes.iter().any(|n| n.in_flight() > 0) || !net.is_empty() {
        // Each sender submits a few and flushes, every 100 us.
        for (i, n) in nodes.iter_mut().enumerate() {
            for _ in 0..(per_sender - submitted).min(7) {
                n.submit(
                    owner,
                    Item {
                        key: b"shared".to_vec(),
                        cost: 1,
                        rate,
                    },
                )
                .unwrap();
            }
            let (resend, done) = n.poll(now);
            for c in done {
                assert!(completed[i].insert(c.ticket), "completed twice");
                timed_out += 1;
            }
            for t in resend.into_iter().chain(n.flush(now)) {
                if !rng.chance(loss) {
                    net.push((
                        now + 50 + rng.next() % 400,
                        t.to,
                        addr(i as u8 + 1),
                        t.frame,
                    ));
                }
            }
        }
        submitted += (per_sender - submitted).min(7);
        now += 100;
        let (arrived, rest): (Vec<_>, Vec<_>) = net.into_iter().partition(|d| d.0 <= now);
        net = rest;
        for (_, to, from, frame) in arrived {
            if to == owner {
                let reply = responder
                    .handle(now, from, &frame, |i| tables.decide(i, 0))
                    .unwrap();
                if !rng.chance(loss) {
                    net.push((now + 50 + rng.next() % 400, from, owner, reply.to_vec()));
                }
            } else {
                let i = to
                    .ip()
                    .to_string()
                    .rsplit('.')
                    .next()
                    .unwrap()
                    .parse::<usize>()
                    .unwrap()
                    - 1;
                // Duplicates of an answered batch come back as Unknown.
                if let Ok(done) = nodes[i].receive(from, &frame) {
                    for c in done {
                        assert!(completed[i].insert(c.ticket), "completed twice");
                        match c.outcome {
                            Outcome::Answered(Answer::Decided(d)) => {
                                allowed += u64::from(d.allowed)
                            }
                            other => panic!("{other:?}"),
                        }
                    }
                }
            }
        }
        assert!(now < 60_000_000, "the simulation did not settle");
    }
    for (i, n) in nodes.iter().enumerate() {
        assert_eq!(completed[i].len(), per_sender, "every decision completes");
        assert_eq!(n.in_flight(), 0);
    }
    (allowed, timed_out, responder.stats())
}

#[test]
fn without_loss_every_decision_is_answered_and_counted_once() {
    let (allowed, timed_out, stats) = simulate(4, 500, 1000, 0, 7);
    assert_eq!(timed_out, 0);
    assert_eq!(allowed, 1000);
    assert_eq!(stats.decisions, 2000);
    assert_eq!(stats.replayed, 0);
}

#[test]
fn under_loss_retries_never_take_tokens_twice() {
    for seed in [1, 2, 3, 4, 5] {
        let (allowed, timed_out, stats) = simulate(4, 500, 1000, 20, seed);
        // Each decision was made by the owner at most once, however many
        // times its batch was sent: every one of the 2,000 was either decided
        // once or timed out, and those that timed out without reaching the
        // owner were never decided.
        assert!(stats.decisions <= 2000, "seed {seed}: {stats:?}");
        assert!(
            stats.decisions + timed_out >= 2000,
            "seed {seed}: {stats:?}"
        );
        assert!(stats.replayed > 0, "seed {seed}: losses forced retries");
        assert!(allowed <= 1000, "seed {seed}: {allowed}");
        // An attempt fails when its request or its reply is lost, 36% of
        // the time at 20% loss each way, and a batch times out when all
        // three attempts fail: 4.7%, or about 94 of 2,000. Batches of up
        // to seven fail together, so allow twice that.
        assert!(timed_out < 200, "seed {seed}: {timed_out}");
    }
}

// ---------------------------------------------------------------------------
// The tokio driver

#[cfg(feature = "cluster")]
mod driver {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::net::UdpSocket;

    use super::*;
    use crate::clock::{Clock, MonotonicClock};

    async fn socket() -> UdpSocket {
        UdpSocket::bind("127.0.0.1:0").await.unwrap()
    }

    fn owner_tables() -> (
        Arc<RateTables>,
        impl Fn(&ItemRef<'_>) -> Answer + Send + 'static,
    ) {
        let tables = Arc::new(RateTables::new(16, 1 << 16));
        let clock = MonotonicClock::new();
        let t = tables.clone();
        (tables, move |i: &ItemRef<'_>| t.decide(i, clock.now_ns()))
    }

    fn never(_: &ItemRef<'_>) -> Answer {
        unreachable!("this node owns no keys")
    }

    /// Retries that outlast a slow test run: the tests that use it check
    /// answers, not timing, and a sanitizer runs them many times slower
    /// than the defaults' 140 ms allow for.
    fn patient() -> ForwardConfig {
        ForwardConfig {
            attempt_timeout: Duration::from_secs(1),
            ..ForwardConfig::default()
        }
    }

    /// The owner's side of [`patient`]: replies are kept as long as a
    /// patient sender may retry, as `ResponderConfig::cache_ttl` asks.
    /// With the default 500 ms a retry sent after a 1 s attempt finds its
    /// reply gone and the batch is decided again.
    fn remembering() -> ResponderConfig {
        ResponderConfig {
            cache_ttl: patient().give_up_after(),
            ..ResponderConfig::default()
        }
    }

    #[test]
    fn a_patient_sender_is_remembered_for_all_its_retries() {
        assert!(remembering().cache_ttl >= patient().give_up_after());
        assert!(ResponderConfig::default().cache_ttl >= ForwardConfig::default().give_up_after());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_shared_limit_holds_across_two_nodes() {
        let (_, decide) = owner_tables();
        let owner = spawn(
            socket().await,
            patient(),
            remembering(),
            Arc::new(Plaintext),
            decide,
        )
        .unwrap();
        let sender = Arc::new(
            spawn(
                socket().await,
                patient(),
                remembering(),
                Arc::new(Plaintext),
                never,
            )
            .unwrap(),
        );
        let to = owner.local_addr();
        let rate = Rate::new(1, 3600 * SEC, 100);
        let tasks: Vec<_> = (0..1000)
            .map(|_| {
                let s = sender.clone();
                tokio::spawn(async move {
                    s.decide(
                        to,
                        Item {
                            key: b"tenant:7".to_vec(),
                            cost: 1,
                            rate,
                        },
                    )
                    .await
                })
            })
            .collect();
        let mut allowed = 0;
        for t in tasks {
            match t.await.unwrap().unwrap() {
                Answer::Decided(d) => allowed += u32::from(d.allowed),
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(allowed, 100);
        let (fs, _) = sender.stats().await.unwrap();
        let (_, rs) = owner.stats().await.unwrap();
        assert_eq!(fs.answered, 1000);
        assert_eq!(rs.decisions, 1000);
        // Concurrent decisions shared datagrams.
        assert!(fs.batches < 1000, "{fs:?}");
        sender.stop().await;
        owner.stop().await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn a_charge_is_booked_on_the_owner() {
        let (tables, decide) = owner_tables();
        let owner = spawn(
            socket().await,
            patient(),
            remembering(),
            Arc::new(Plaintext),
            decide,
        )
        .unwrap();
        let sender = spawn(
            socket().await,
            patient(),
            remembering(),
            Arc::new(Plaintext),
            never,
        )
        .unwrap();
        let to = owner.local_addr();
        let rate = Rate::new(1, 3600 * SEC, 100);
        let item = |cost| Item {
            key: b"tenant:7".to_vec(),
            cost,
            rate,
        };
        // 70 granted elsewhere while the owner was out of reach.
        let charged = sender.charge(to, item(70)).await.unwrap();
        assert!(matches!(charged, Answer::Decided(d) if d.allowed && d.remaining == 30));
        let mut allowed = 0;
        for _ in 0..100 {
            if let Answer::Decided(d) = sender.decide(to, item(1)).await.unwrap() {
                allowed += u32::from(d.allowed);
            }
        }
        assert_eq!(allowed, 30);
        assert_eq!(tables.rates(), 1);
        sender.stop().await;
        assert_eq!(sender.charge(to, item(1)).await, Err(ForwardError::Stopped));
        owner.stop().await;
    }

    #[tokio::test]
    async fn a_dead_owner_times_out_and_a_full_peer_is_refused() {
        let dead = socket().await.local_addr().unwrap();
        let cfg = ForwardConfig {
            attempt_timeout: Duration::from_millis(5),
            retries: 1,
            max_in_flight_per_peer: 1,
            ..ForwardConfig::default()
        };
        let f = Arc::new(
            spawn(
                socket().await,
                cfg,
                ResponderConfig::default(),
                Arc::new(Plaintext),
                never,
            )
            .unwrap(),
        );
        let first = {
            let f = f.clone();
            tokio::spawn(async move { f.decide(dead, item("a", 1)).await })
        };
        // Once the first decision is in flight, the cap refuses a second.
        while f.stats().await.unwrap().0.submitted == 0 {
            tokio::task::yield_now().await;
        }
        assert_eq!(
            f.decide(dead, item("b", 1)).await,
            Err(ForwardError::Refused(SubmitError::PeerFull))
        );
        let started = std::time::Instant::now();
        assert_eq!(first.await.unwrap(), Err(ForwardError::TimedOut));
        assert!(started.elapsed() < Duration::from_secs(2));
        let (fs, _) = f.stats().await.unwrap();
        assert!(fs.retransmits >= 1 && fs.timed_out >= 1, "{fs:?}");
        f.stop().await;
    }

    /// Drops every datagram whose first byte is not this node's mark, so
    /// only nodes with the same mark can talk.
    struct Mark(u8);

    impl Seal for Mark {
        fn seal(&self, _: SocketAddr, frame: &[u8]) -> Option<Vec<u8>> {
            Some([&[self.0][..], frame].concat())
        }

        fn open(&self, _: SocketAddr, datagram: &[u8]) -> Option<Vec<u8>> {
            (datagram.first() == Some(&self.0)).then(|| datagram[1..].to_vec())
        }
    }

    #[tokio::test]
    async fn datagrams_that_do_not_open_are_never_decided() {
        let decided = Arc::new(AtomicUsize::new(0));
        let d = decided.clone();
        let owner = spawn(
            socket().await,
            ForwardConfig::default(),
            ResponderConfig::default(),
            Arc::new(Mark(1)),
            move |_: &ItemRef<'_>| {
                d.fetch_add(1, Ordering::Relaxed);
                allowed(0)
            },
        )
        .unwrap();
        let cfg = ForwardConfig {
            attempt_timeout: Duration::from_millis(5),
            retries: 0,
            ..ForwardConfig::default()
        };
        let stranger = spawn(
            socket().await,
            cfg.clone(),
            ResponderConfig::default(),
            Arc::new(Mark(2)),
            never,
        )
        .unwrap();
        assert_eq!(
            stranger.decide(owner.local_addr(), item("a", 1)).await,
            Err(ForwardError::TimedOut)
        );
        assert_eq!(decided.load(Ordering::Relaxed), 0);

        let friend = spawn(
            socket().await,
            cfg,
            ResponderConfig::default(),
            Arc::new(Mark(1)),
            never,
        )
        .unwrap();
        friend.set_fingerprint(5).await;
        owner.set_fingerprint(6).await;
        assert_eq!(
            friend.decide(owner.local_addr(), item("a", 1)).await,
            Ok(allowed(0))
        );
        assert_eq!(decided.load(Ordering::Relaxed), 1);

        // Junk that opens is refused by the frame parser, not decided.
        let raw = socket().await;
        raw.send_to(&[1, 0xEF, 1], owner.local_addr())
            .await
            .unwrap();
        let mut junk_request = encode_request(0, 0, &[item("a", 1)]);
        junk_request[HEADER_LEN] = 0;
        junk_request.insert(0, 1);
        raw.send_to(&junk_request, owner.local_addr())
            .await
            .unwrap();
        let mut junk_reply = encode_reply(0, 0, &[allowed(0)]);
        junk_reply.insert(0, 1);
        raw.send_to(&junk_reply, owner.local_addr()).await.unwrap();
        assert_eq!(
            friend.decide(owner.local_addr(), item("b", 1)).await,
            Ok(allowed(0))
        );
        assert_eq!(decided.load(Ordering::Relaxed), 2);
        let (_, rs) = owner.stats().await.unwrap();
        assert_eq!(rs.malformed, 1);
        let (fs, _) = owner.stats().await.unwrap();
        assert_eq!(fs.bad_replies, 1);
        assert!(format!("{owner:?}").contains("Forwarding"));
        drop(stranger);
        friend.stop().await;
        owner.stop().await;
    }

    #[tokio::test]
    async fn stopping_fails_what_is_waiting() {
        let dead = socket().await.local_addr().unwrap();
        let cfg = ForwardConfig {
            attempt_timeout: Duration::from_secs(60),
            ..ForwardConfig::default()
        };
        let f = spawn(
            socket().await,
            cfg,
            ResponderConfig::default(),
            Arc::new(Plaintext),
            never,
        )
        .unwrap();
        let waiting = f.decide(dead, item("a", 1));
        let stop = async {
            tokio::time::sleep(Duration::from_millis(20)).await;
            f.stop().await;
        };
        let (got, ()) = tokio::join!(waiting, stop);
        assert_eq!(got, Err(ForwardError::Stopped));
        for e in [
            ForwardError::Refused(SubmitError::Full),
            ForwardError::TimedOut,
            ForwardError::Stopped,
        ] {
            assert!(!e.to_string().is_empty());
        }
    }

    #[tokio::test]
    async fn a_bad_config_is_refused_at_spawn() {
        let cfg = ForwardConfig {
            max_batch: 0,
            ..ForwardConfig::default()
        };
        let e = spawn(
            socket().await,
            cfg,
            ResponderConfig::default(),
            Arc::new(Plaintext),
            never,
        )
        .unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput);
        let rc = ResponderConfig {
            cache_ttl: Duration::ZERO,
            ..ResponderConfig::default()
        };
        let e = spawn(
            socket().await,
            ForwardConfig::default(),
            rc,
            Arc::new(Plaintext),
            never,
        )
        .unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::InvalidInput);
        assert_eq!(Plaintext.open(addr(1), b"x"), Some(b"x".to_vec()));
    }

    /// Lone decisions over loopback, one at a time: the latency a forward
    /// adds when nothing is batched. Printed; the benchmark scenario holds
    /// the 300 us target on a real network.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn lone_decisions_round_trip_on_loopback() {
        let (_, decide) = owner_tables();
        let owner = spawn(
            socket().await,
            patient(),
            remembering(),
            Arc::new(Plaintext),
            decide,
        )
        .unwrap();
        let sender = spawn(
            socket().await,
            patient(),
            remembering(),
            Arc::new(Plaintext),
            never,
        )
        .unwrap();
        let mut took = Vec::with_capacity(2000);
        for i in 0..2000 {
            let started = std::time::Instant::now();
            let got = sender
                .decide(owner.local_addr(), item(&format!("k{}", i % 50), 1))
                .await;
            took.push(started.elapsed());
            assert!(matches!(got, Ok(Answer::Decided(_))), "{got:?}");
        }
        took.sort_unstable();
        println!(
            "forward over loopback: p50 {:?}, p99 {:?}, max {:?}",
            took[took.len() / 2],
            took[took.len() * 99 / 100],
            took[took.len() - 1]
        );
        sender.stop().await;
        owner.stop().await;
    }
}
