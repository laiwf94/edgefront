use std::time::Duration;

use proptest::prelude::*;

use super::*;
use crate::cluster::forward::{Answer, ItemRef, Op};

const SEC: u64 = 1_000_000_000;
const MS: u64 = 1_000_000;

fn fallback() -> Fallback {
    Fallback::new(FallbackConfig::default()).unwrap()
}

/// A fallback that counts `n` members, all reachable.
fn with_members(n: usize) -> Fallback {
    let f = fallback();
    let ids: Vec<String> = (0..n).map(|i| format!("n{i}")).collect();
    assert_eq!(f.observe(0, ids.iter().map(|i| (i.as_str(), true))), (n, n));
    f
}

fn allowed(d: Result<Decision, Refusal>) -> bool {
    d.unwrap().allowed
}

// ---------------------------------------------------------------------------
// Shares

#[test]
fn a_share_divides_the_rate_exactly_and_the_burst_down() {
    let rate = Rate::new(1000, SEC, 1000);
    assert_eq!(share(rate, 1, 5), Rate::new(1, 5 * MS, 200));
    assert_eq!(share(rate, 3, 5), Rate::new(3, 5 * MS, 600));
    // A fifth of 3 a second is 3 every 5 seconds.
    assert_eq!(share(Rate::new(3, SEC, 3), 1, 5), Rate::new(3, 5 * SEC, 1));
    // The whole, or more, is the rate itself.
    for (n, d) in [(1, 1), (5, 5), (6, 5)] {
        assert_eq!(share(rate, n, d), rate);
    }
    // A zero denominator is taken as one, and nothing of it is no rate.
    assert_eq!(share(rate, 2, 0), rate);
    assert!(share(rate, 0, 0).ticks().is_err());
    // Too fine for 64 bits: both halves lose their low bits alike.
    let fine = share(Rate::new(u64::MAX, u64::MAX - 1, 7), 3, 5);
    let want = (u64::MAX as f64 * 3.0) / ((u64::MAX - 1) as f64 * 5.0);
    assert!((fine.tokens as f64 / fine.period_ns as f64 - want).abs() < 1e-12);
    assert_eq!(fine.burst, 4);
    // An invalid rate stays invalid.
    assert!(share(Rate::new(0, SEC, 1), 1, 3).ticks().is_err());
    assert!(share(Rate::new(1, SEC, 0), 1, 3).ticks().is_err());
}

proptest! {
    #[test]
    fn shares_never_add_up_to_more_than_the_whole(
        tokens in 1u64..1_000_000,
        period in 1u64..100 * SEC,
        burst in 1u64..1_000_000,
        den in 1usize..64,
    ) {
        let rate = Rate::new(tokens, period, burst);
        let one = share(rate, 1, den);
        // The rate is exact: tokens / period scaled by 1 / den.
        prop_assert_eq!(
            u128::from(one.tokens) * u128::from(period) * den as u128,
            u128::from(tokens) * u128::from(one.period_ns)
        );
        // den shares hold no more than the burst, unless one token each
        // is already more.
        prop_assert!(u128::from(one.burst) * den as u128 <= u128::from(burst.max(den as u64)));
        prop_assert!(one.burst >= 1);
        // Any split of the members adds up to at most the whole.
        for m in 1..=den {
            let part = share(rate, m, den);
            let rest = share(rate, den - m, den);
            if m < den {
                prop_assert!(part.burst + rest.burst <= burst.max(2));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The census

#[test]
fn members_are_remembered_for_member_memory_after_they_were_last_seen() {
    let f = Fallback::new(FallbackConfig {
        member_memory: Duration::from_secs(10),
        ..FallbackConfig::default()
    })
    .unwrap();
    assert_eq!((f.members(), f.reachable()), (1, 1));
    assert_eq!(
        f.observe(0, [("a", true), ("b", true), ("c", true)]),
        (3, 3)
    );
    // c is cut off: still counted, no longer reachable.
    assert_eq!(
        f.observe(SEC, [("a", true), ("b", true), ("c", false)]),
        (3, 2)
    );
    // Unlisted is the same as unreachable.
    assert_eq!(f.observe(5 * SEC, [("a", true), ("b", true)]), (3, 2));
    assert_eq!(f.ring_members(), ["a", "b", "c"]);
    // Ten seconds after it was last seen alive, it is gone.
    assert_eq!(f.observe(10 * SEC, [("a", true), ("b", true)]), (3, 2));
    assert_eq!(f.observe(10 * SEC + 1, [("a", true), ("b", true)]), (2, 2));
    assert_eq!(f.ring_members(), ["a", "b"]);
    // And a join counts at once.
    assert_eq!(
        f.observe(11 * SEC, [("a", true), ("b", true), ("d", true)]),
        (3, 3)
    );
    // An observation from the past does not move a member's time back.
    assert_eq!(f.observe(SEC, [("a", true)]), (3, 1));
    assert_eq!(f.observe(20 * SEC, [("b", true), ("d", true)]), (3, 2));
    assert_eq!(f.observe(21 * SEC + 1, [("b", true), ("d", true)]), (2, 2));
    // Nothing observed still counts this node.
    assert_eq!(f.observe(100 * SEC, []), (1, 1));
    assert!(format!("{f:?}").contains("members: 1"));
}

#[test]
fn rates_follow_the_census() {
    let f = with_members(5);
    let rate = Rate::new(1000, SEC, 1000);
    assert_eq!(f.local_rate(rate), Rate::new(1, 5 * MS, 200));
    assert_eq!(f.owner_rate(rate), rate);
    let ids = ["n0", "n1", "n2", "n3", "n4"];
    f.observe(SEC, ids.iter().enumerate().map(|(i, id)| (*id, i < 3)));
    assert_eq!(f.owner_rate(rate), Rate::new(3, 5 * MS, 600));
    assert_eq!(f.local_rate(rate), Rate::new(1, 5 * MS, 200));
}

#[cfg(feature = "cluster")]
#[test]
fn only_members_swim_holds_alive_are_reachable() {
    use edgefront_core::cluster::swim::{Member, State};
    let member = |id: &str, state| Member {
        id: id.into(),
        addr: "127.0.0.1:1".parse().unwrap(),
        meta: String::new(),
        state,
        incarnation: 0,
    };
    let f = fallback();
    let all = [
        member("a", State::Alive),
        member("b", State::Suspect),
        member("c", State::Alive),
    ];
    // b was never seen alive, so it is not counted yet.
    assert_eq!(f.observe_swim(0, &all), (2, 2));
    let later = [
        member("a", State::Alive),
        member("b", State::Suspect),
        member("c", State::Dead),
    ];
    assert_eq!(f.observe_swim(SEC, &later), (2, 1));
    let back = [
        member("a", State::Alive),
        member("b", State::Alive),
        member("c", State::Suspect),
    ];
    assert_eq!(f.observe_swim(2 * SEC, &back), (3, 2));
}

// ---------------------------------------------------------------------------
// Routing

#[test]
fn an_unreachable_owner_is_probed_once_per_interval() {
    let f = fallback();
    assert_eq!(f.route("b", 0), Route::Forward);
    f.failed("b", 0);
    assert!(f.is_down("b"));
    assert_eq!(f.route("b", 0), Route::Local);
    assert_eq!(f.route("b", 249 * MS), Route::Local);
    // Other owners are not affected.
    assert_eq!(f.route("c", 0), Route::Forward);
    assert_eq!(f.route("b", 250 * MS), Route::Probe);
    assert_eq!(f.route("b", 250 * MS), Route::Local);
    // The probe failed too: the next is an interval after that.
    f.failed("b", 300 * MS);
    assert_eq!(f.route("b", 500 * MS), Route::Local);
    assert_eq!(f.route("b", 550 * MS), Route::Probe);
    assert!(f.reached("b", 560 * MS).is_empty());
    assert_eq!(f.route("b", 560 * MS), Route::Forward);
    // Reaching an owner that was never down does nothing.
    assert!(f.reached("c", 0).is_empty());
    let s = f.stats();
    assert_eq!((s.failures, s.probes, s.recoveries), (1, 2, 1));
}

/// A failed forward to an owner the membership holds reachable is a
/// moment's loss, not a partition: the owner decides at the whole rate,
/// leaving nothing for a local budget, so later decisions keep going to
/// it. Only once the membership loses the owner do its keys go local.
#[test]
fn an_owner_the_membership_holds_reachable_is_still_forwarded_to() {
    let f = with_members(3);
    let rate = Rate::new(1000, SEC, 1000);
    assert!(f.is_reachable("n1") && !f.is_reachable("b"));
    f.failed("n1", 0);
    assert!(f.is_down("n1"));
    // The decision whose forward failed was decided locally.
    assert!(allowed(f.decide("n1", b"k", 1, rate, 0)));
    for now in [0, MS, 249 * MS, 250 * MS, 251 * MS] {
        assert_eq!(f.route("n1", now), Route::Forward, "at {now}");
    }
    // The next answer clears it and charges the local grant.
    let charges = f.reached("n1", MS);
    assert_eq!(charges.len(), 1);
    assert_eq!(charges[0].item.cost, 1);
    assert!(!f.is_down("n1"));
    // Once the membership holds n1 unreachable, a failure sends its keys
    // to the local budget until a probe.
    f.observe(SEC, [("n0", true), ("n1", false), ("n2", true)]);
    assert!(!f.is_reachable("n1"));
    f.failed("n1", SEC);
    assert_eq!(f.route("n1", SEC), Route::Local);
    assert_eq!(f.route("n1", SEC + 250 * MS), Route::Probe);
    // Alive again: forwarded to, though the probe has not been answered.
    f.observe(2 * SEC, [("n0", true), ("n1", true), ("n2", true)]);
    assert_eq!(f.route("n1", 2 * SEC), Route::Forward);
    assert!(f.is_down("n1"));
    let s = f.stats();
    assert_eq!((s.failures, s.probes, s.recoveries), (2, 1, 1));
}

#[test]
fn one_probe_goes_however_many_threads_ask() {
    let f = fallback();
    f.failed("b", 0);
    let probes: usize = std::thread::scope(|s| {
        let hs: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    (0..1000)
                        .filter(|_| f.route("b", SEC) == Route::Probe)
                        .count()
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).sum()
    });
    assert_eq!(probes, 1);
}

// ---------------------------------------------------------------------------
// Local budgets

#[test]
fn a_local_budget_is_one_members_share() {
    let f = with_members(5);
    let rate = Rate::new(1000, SEC, 1000);
    // A full share of the burst at once, then nothing.
    let at_once = (0..1000)
        .filter(|_| allowed(f.decide("n1", b"k", 1, rate, 0)))
        .count();
    assert_eq!(at_once, 200);
    let d = f.decide("n1", b"k", 1, rate, 0).unwrap();
    assert!(!d.allowed);
    assert_eq!(d.retry_after_ns, 5 * MS);
    // Then a fifth of the rate: 200 a second, asked every 100 us.
    let mut over_time = 0;
    let mut now = 0;
    while now < 10 * SEC {
        now += 100_000;
        if allowed(f.decide("n1", b"k", 1, rate, now)) {
            over_time += 1;
        }
    }
    assert!((1999..=2001).contains(&over_time), "{over_time}");
    // Each key has its own budget.
    assert!(allowed(f.decide("n1", b"other", 1, rate, now)));
    assert_eq!(f.keys(), 2);
    let s = f.stats();
    assert_eq!(s.decided, 1001 + 100_000 + 1);
    assert_eq!(s.allowed, 200 + over_time as u64 + 1);
}

#[test]
fn a_change_of_members_or_rate_keeps_the_debt() {
    let f = with_members(2);
    let rate = Rate::new(100, SEC, 100);
    for _ in 0..50 {
        assert!(allowed(f.decide("o", b"k", 1, rate, 0)));
    }
    assert!(!allowed(f.decide("o", b"k", 1, rate, 0)));
    // Four members: the share halves, and the bucket is still empty.
    f.observe(0, [("n0", true), ("n1", true), ("x", true), ("y", true)]);
    let d = f.decide("o", b"k", 1, rate, 0).unwrap();
    assert!(!d.allowed);
    assert_eq!(d.retry_after_ns, 40 * MS);
    assert!(allowed(f.decide("o", b"k", 1, rate, 40 * MS)));
    // A new rate for the key moves it too.
    let faster = Rate::new(400, SEC, 400);
    assert!(allowed(f.decide("o", b"k", 1, faster, 50 * MS)));
    assert_eq!(f.keys(), 1);
}

#[test]
fn what_cannot_be_decided_is_refused() {
    let f = Fallback::new(FallbackConfig {
        max_keys: 2,
        ..FallbackConfig::default()
    })
    .unwrap();
    let rate = Rate::new(10, SEC, 10);
    assert_eq!(f.decide("o", b"", 1, rate, 0), Err(Refusal::InvalidKey));
    assert_eq!(
        f.decide("o", &[b'k'; MAX_KEY_LEN + 1], 1, rate, 0),
        Err(Refusal::InvalidKey)
    );
    assert_eq!(
        f.decide("o", b"k", 1, Rate::new(0, SEC, 1), 0),
        Err(Refusal::InvalidRate)
    );
    assert_eq!(
        f.decide("o", b"k", 11, rate, 0),
        Err(Refusal::CostExceedsBurst)
    );
    assert!(f.decide("o", b"a", 1, rate, 0).is_ok());
    assert!(f.decide("o", b"b", 1, rate, 0).is_ok());
    assert_eq!(f.decide("o", b"c", 1, rate, 0), Err(Refusal::Full));
    // Keys already there go on.
    assert!(f.decide("o", b"a", 1, rate, 0).is_ok());
    assert_eq!(f.stats().refused, 5);
    // A rate the share cannot hold leaves the bucket as it was.
    let deep = Rate::new(1, crate::gcra::MAX_TOL_TICKS >> 6, 1);
    f.observe(0, [("p", true), ("q", true)]);
    assert_eq!(f.decide("o", b"a", 1, deep, 0), Err(Refusal::InvalidRate));
}

#[test]
fn configs_out_of_range_are_refused() {
    let bad = [
        (
            FallbackConfig {
                member_memory: Duration::from_millis(999),
                ..FallbackConfig::default()
            },
            FallbackError::MemberMemory,
        ),
        (
            FallbackConfig {
                probe_interval: Duration::ZERO,
                ..FallbackConfig::default()
            },
            FallbackError::ProbeInterval,
        ),
        (
            FallbackConfig {
                max_keys: 0,
                ..FallbackConfig::default()
            },
            FallbackError::MaxKeys,
        ),
    ];
    for (cfg, want) in bad {
        assert_eq!(Fallback::new(cfg).unwrap_err(), want);
        assert!(!want.to_string().is_empty());
    }
}

#[test]
fn threads_share_one_local_budget() {
    let f = with_members(4);
    // 1 an hour, a burst of 4,000: a share of 1,000.
    let rate = Rate::new(1, 3600 * SEC, 4000);
    let allowed: usize = std::thread::scope(|s| {
        let hs: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    (0..1000)
                        .filter(|_| f.decide("o", b"shared", 1, rate, SEC).unwrap().allowed)
                        .count()
                })
            })
            .collect();
        hs.into_iter().map(|h| h.join().unwrap()).sum()
    });
    assert_eq!(allowed, 1000);
}

// ---------------------------------------------------------------------------
// Reconciliation

#[test]
fn a_returning_owner_is_charged_what_its_keys_were_granted() {
    let f = with_members(5);
    let rate = Rate::new(1000, SEC, 1000);
    f.failed("b", 0);
    for _ in 0..150 {
        assert!(allowed(f.decide("b", b"x", 1, rate, 0)));
    }
    assert!(allowed(f.decide("b", b"y", 7, rate, 0)));
    // A key of another owner stays.
    assert!(allowed(f.decide("c", b"z", 5, rate, 0)));
    // 10 ms on, the share (200 a second) has won back 2 of x's 150.
    let mut charges = f.reached("b", 10 * MS);
    charges.sort_by(|a, b| a.item.key.cmp(&b.item.key));
    assert_eq!(
        charges,
        [
            Charge {
                owner: "b".into(),
                item: Item {
                    key: b"x".to_vec(),
                    cost: 148,
                    rate
                }
            },
            Charge {
                owner: "b".into(),
                item: Item {
                    key: b"y".to_vec(),
                    cost: 5,
                    rate
                }
            },
        ]
    );
    assert_eq!(f.keys(), 1);
    // Reaching it again owes nothing more.
    f.failed("b", 20 * MS);
    assert!(f.reached("b", 20 * MS).is_empty());
    let s = f.stats();
    assert_eq!((s.charges, s.charged_tokens), (2, 153));
    // The other owner's key is drained when asked.
    let rest = f.drain(10 * MS);
    assert_eq!(rest.len(), 1);
    assert_eq!(&*rest[0].owner, "c");
    assert_eq!(rest[0].item.cost, 3);
    assert_eq!(f.keys(), 0);
}

#[test]
fn a_charge_that_was_not_delivered_is_handed_over_next_time() {
    let f = with_members(2);
    let rate = Rate::new(100, SEC, 100);
    f.failed("b", 0);
    for _ in 0..30 {
        assert!(allowed(f.decide("b", b"k", 1, rate, 0)));
    }
    let charges = f.reached("b", 0);
    assert_eq!(charges.len(), 1);
    assert_eq!(charges[0].item.cost, 30);
    assert_eq!(f.keys(), 0);
    // The charge was lost: it goes back, and the owner is down again.
    f.failed("b", 0);
    f.restore(&charges[0], 0).unwrap();
    assert_eq!(f.stats().restored, 1);
    // It still counts against the local budget: 50 less 30.
    let more = (0..100)
        .filter(|_| allowed(f.decide("b", b"k", 1, rate, 0)))
        .count();
    assert_eq!(more, 20);
    let again = f.reached("b", 0);
    assert_eq!(again[0].item.cost, 50);
}

#[test]
fn refilled_buckets_are_swept_and_owe_nothing() {
    let f = with_members(2);
    let rate = Rate::new(100, SEC, 100);
    assert!(allowed(f.decide("o", b"a", 10, rate, 0)));
    assert!(allowed(f.decide("o", b"b", 1, rate, 0)));
    // 20 ms later b (1 token at 50 a second) has won it back; a has not.
    assert_eq!(f.sweep(20 * MS), 1);
    assert_eq!(f.keys(), 1);
    assert_eq!(f.sweep(SEC), 1);
    assert_eq!(f.keys(), 0);
    // A bucket that was refused before it took anything owes nothing.
    assert!(f.decide("o", b"c", 51, rate, SEC).is_err());
    f.failed("o", SEC);
    assert!(f.reached("o", SEC).is_empty());
    assert_eq!(f.keys(), 0);
}

// ---------------------------------------------------------------------------
// The owner's side

#[test]
fn owner_tables_run_at_the_reachable_share_and_keep_each_keys_state() {
    let f = with_members(5);
    let tables = RateTables::new(4, 1024);
    let rate = Rate::new(1000, SEC, 1000);
    let take = |now| {
        matches!(
            f_take(&tables, b"k", rate, Op::Take, 1, now),
            Answer::Decided(d) if d.allowed
        )
    };
    f.scale_owner(&tables);
    assert_eq!(tables.share(), (5, 5));
    for _ in 0..500 {
        assert!(take(0));
    }
    // Two members are cut off: this side runs at three fifths, and the
    // half second of debt the 500 left is kept as time: 300 tokens at the
    // new rate, out of a burst of 600.
    let ids = ["n0", "n1", "n2", "n3", "n4"];
    f.observe(0, ids.iter().enumerate().map(|(i, id)| (*id, i < 3)));
    f.scale_owner(&tables);
    assert_eq!(tables.share(), (3, 5));
    assert_eq!((0..1000).filter(|_| take(0)).count(), 300);
    // At 600 a second from then on.
    let mut n = 0;
    for ms in 1..=1000 {
        n += (0..10).filter(|_| take(ms * MS)).count();
    }
    assert!((599..=601).contains(&n), "{n}");
    // A table made now starts at the share too.
    let other = Rate::new(50, SEC, 50);
    let got = (0..100)
        .filter(|_| {
            matches!(
                f_take(&tables, b"k", other, Op::Take, 1, 2 * SEC),
                Answer::Decided(d) if d.allowed
            )
        })
        .count();
    assert_eq!(got, 30);
    // Healed: the whole rate again.
    f.observe(3 * SEC, ids.iter().map(|id| (*id, true)));
    f.scale_owner(&tables);
    assert_eq!(tables.share(), (5, 5));
    assert_eq!((0..2000).filter(|_| take(4 * SEC)).count(), 1000);
}

fn f_take(tables: &RateTables, key: &[u8], rate: Rate, op: Op, cost: u64, now: u64) -> Answer {
    tables.decide(
        &ItemRef {
            key,
            cost,
            rate,
            op,
        },
        now,
    )
}

#[test]
fn a_charge_is_booked_into_debt() {
    let tables = RateTables::new(4, 1024);
    let rate = Rate::new(100, SEC, 100);
    let Answer::Decided(d) = f_take(&tables, b"k", rate, Op::Charge, 150, 0) else {
        panic!()
    };
    // A cost above the burst books the burst.
    assert!(d.allowed);
    assert_eq!(d.remaining, 0);
    assert!(matches!(
        f_take(&tables, b"k", rate, Op::Take, 1, 0),
        Answer::Decided(d) if !d.allowed && d.retry_after_ns == 10 * MS
    ));
    // Charged twice over: in debt a further second.
    f_take(&tables, b"k", rate, Op::Charge, 100, 0);
    assert!(matches!(
        f_take(&tables, b"k", rate, Op::Take, 1, 0),
        Answer::Decided(d) if !d.allowed && d.retry_after_ns == SEC + 10 * MS
    ));
    // An empty key is refused, as for a take.
    assert_eq!(
        f_take(&tables, b"", rate, Op::Charge, 1, 0),
        Answer::Refused(Refusal::InvalidKey)
    );
}

#[test]
fn setting_the_same_share_again_changes_nothing() {
    let tables = RateTables::new(4, 1024);
    let rate = Rate::new(10, SEC, 10);
    tables.set_share(1, 2);
    tables.set_share(1, 2);
    assert_eq!(
        (0..20)
            .filter(|_| matches!(f_take(&tables, b"k", rate, Op::Take, 1, 0), Answer::Decided(d) if d.allowed))
            .count(),
        5
    );
}

// ---------------------------------------------------------------------------
// A partition, end to end

/// Five nodes and one key owned by n0 under 1,000 a second with a burst of
/// 1,000. Every node gets the same steady load, well over the limit; the
/// network splits {n0, n1, n2} from {n3, n4} for ten seconds, then heals.
/// Nodes forward to the owner when they can reach it, and otherwise
/// decide from their fallback.
#[test]
fn a_partition_keeps_each_side_to_its_share_and_converges_after_healing() {
    let rate = Rate::new(1000, SEC, 1000);
    let ids = ["n0", "n1", "n2", "n3", "n4"];
    let nodes: Vec<Fallback> = ids.iter().map(|_| with_members(5)).collect();
    let owner = RateTables::new(4, 1024);
    nodes[0].scale_owner(&owner);
    let side = |i: usize| usize::from(i >= 3);
    let mut partitioned = false;
    // Per node, per second.
    let mut allowed = vec![[0u64; 5]; 16];
    let step = 100_000; // each node asks every 100 us: 10,000 a second.
    let ask = |i: usize, now: u64, partitioned: bool, nodes: &[Fallback]| -> bool {
        let reachable = !partitioned || side(i) == 0;
        if i == 0 {
            return matches!(
                f_take(&owner, b"k", rate, Op::Take, 1, now),
                Answer::Decided(d) if d.allowed
            );
        }
        match nodes[i].route("n0", now) {
            Route::Forward | Route::Probe if reachable => {
                for c in nodes[i].reached("n0", now) {
                    f_take(
                        &owner,
                        &c.item.key,
                        c.item.rate,
                        Op::Charge,
                        c.item.cost,
                        now,
                    );
                }
                matches!(
                    f_take(&owner, b"k", rate, Op::Take, 1, now),
                    Answer::Decided(d) if d.allowed
                )
            }
            Route::Forward | Route::Probe => {
                // No reply: the forward times out 140 ms later, and the
                // request is decided locally then.
                nodes[i].failed("n0", now);
                nodes[i].decide("n0", b"k", 1, rate, now).unwrap().allowed
            }
            Route::Local => nodes[i].decide("n0", b"k", 1, rate, now).unwrap().allowed,
        }
    };
    let mut now = 0;
    while now < 16 * SEC {
        now += step;
        let sec = ((now - 1) / SEC) as usize;
        if now == 3 * SEC + step {
            partitioned = true;
        }
        if now == 13 * SEC + step {
            partitioned = false;
        }
        // SWIM suspects the far side a second into the partition and sees
        // it alive again a second after it heals.
        if now % (100 * MS) == 0 {
            let split = (4 * SEC..14 * SEC).contains(&now);
            for (i, f) in nodes.iter().enumerate() {
                let sees = |j: usize| !split || side(i) == side(j);
                f.observe(now, ids.iter().enumerate().map(|(j, id)| (*id, sees(j))));
            }
            nodes[0].scale_owner(&owner);
        }
        for (i, count) in allowed[sec].iter_mut().enumerate() {
            *count += u64::from(ask(i, now, partitioned, &nodes));
        }
    }
    let per_side = |sec: usize, s: usize| -> u64 {
        (0..5)
            .filter(|&i| side(i) == s)
            .map(|i| allowed[sec][i])
            .sum()
    };
    let total = |sec: usize| per_side(sec, 0) + per_side(sec, 1);
    for sec in 0..16 {
        println!("{sec}: near {} far {}", per_side(sec, 0), per_side(sec, 1));
    }
    // Before: the burst, then the rate.
    assert_eq!(total(0), 2000 - 1);
    for sec in 1..3 {
        assert!((999..=1001).contains(&total(sec)), "{sec}: {}", total(sec));
    }
    // During: the far side starts with its share of the burst (400) and
    // keeps to its two fifths of the rate.
    assert!(per_side(3, 1) <= 400 + 400 + 1, "{}", per_side(3, 1));
    // The near side is held to its share once SWIM suspects the far side,
    // a second in; until then its owner decides at the whole rate.
    assert!(per_side(3, 0) <= 1001, "{}", per_side(3, 0));
    for sec in 4..13 {
        let far = per_side(sec, 1);
        assert!((399..=401).contains(&far), "{sec}: far side {far}");
    }
    for sec in 6..13 {
        let near = per_side(sec, 0);
        assert!((599..=601).contains(&near), "{sec}: near side {near}");
        assert!((998..=1002).contains(&total(sec)), "{sec}: {}", total(sec));
    }
    // After: the far nodes probe within 250 ms, hand over their spending,
    // and the cluster is back at the limit within two seconds.
    for sec in 13..16 {
        assert!(total(sec) <= 1000 + 1000 / 5 * 2, "{sec}: {}", total(sec));
    }
    for sec in 14..16 {
        assert!((999..=1001).contains(&total(sec)), "{sec}: {}", total(sec));
    }
    for f in &nodes[3..] {
        assert!(!f.is_down("n0"));
        assert_eq!(f.keys(), 0);
        assert!(f.stats().charged_tokens > 0);
    }
}
