use std::collections::HashSet;

use proptest::prelude::*;

use super::*;

fn nodes(n: usize) -> Vec<(String, u32)> {
    (0..n).map(|i| (format!("node-{i}"), 1)).collect()
}

fn ring(n: usize) -> Ring {
    Ring::new(&RingConfig::default(), nodes(n)).unwrap()
}

fn keys(n: usize) -> impl Iterator<Item = Vec<u8>> {
    (0..n).map(|i| format!("client:{i}").into_bytes())
}

/// Each node's share of the circle as a multiple of its fair share.
fn spread(r: &Ring) -> (f64, f64) {
    let total: u32 = r.nodes().map(|id| r.weight(id).unwrap()).sum();
    r.shares()
        .iter()
        .fold((f64::MAX, 0.0f64), |(lo, hi), (id, s)| {
            let fair = r.weight(id).unwrap() as f64 / total as f64;
            (lo.min(s / fair), hi.max(s / fair))
        })
}

#[test]
fn an_empty_ring_owns_nothing() {
    let r = Ring::new(&RingConfig::default(), Vec::<(String, u32)>::new()).unwrap();
    assert!(r.is_empty());
    assert_eq!(r.len(), 0);
    assert_eq!(r.owner(b"k"), None);
    assert_eq!(r.owner_of_hash(0), None);
    assert!(r.owners(b"k", 3).is_empty());
    assert!(r.shares().is_empty());
}

#[test]
fn one_node_owns_every_key() {
    let r = ring(1);
    assert_eq!(r.len(), 1);
    assert!(!r.is_empty());
    for k in keys(1000) {
        assert_eq!(r.owner(&k), Some("node-0"));
    }
    assert_eq!(r.owners(b"k", 5), ["node-0"]);
    let shares = r.shares();
    assert_eq!(shares.len(), 1);
    assert!((shares[0].1 - 1.0).abs() < 1e-9, "{shares:?}");
}

#[test]
fn one_point_is_the_whole_circle() {
    let cfg = RingConfig {
        vnodes: 1,
        ..RingConfig::default()
    };
    let r = Ring::new(&cfg, [("only", 1)]).unwrap();
    assert_eq!(r.shares(), [("only", 1.0)]);
    assert_eq!(r.owner_of_hash(u64::MAX), Some("only"));
    assert_eq!(r.owner_of_hash(0), Some("only"));
}

#[test]
fn keys_past_the_last_point_wrap_to_the_first() {
    let r = ring(3);
    let first = r.points[0];
    let last = *r.points.last().unwrap();
    let first_owner = r.nodes[first.node as usize].id.as_str();
    assert_eq!(r.owner_of_hash(u64::MAX), Some(first_owner));
    assert_eq!(r.owner_of_hash(first.hash), Some(first_owner));
    assert_eq!(
        r.owner_of_hash(last.hash),
        Some(r.nodes[last.node as usize].id.as_str())
    );
    if last.hash < u64::MAX {
        assert_eq!(r.owner_of_hash(last.hash + 1), Some(first_owner));
    }
}

#[test]
fn the_order_nodes_come_in_does_not_matter() {
    let mut forward = nodes(7);
    let a = Ring::new(&RingConfig::default(), forward.clone()).unwrap();
    forward.reverse();
    forward.swap(1, 4);
    let b = Ring::new(&RingConfig::default(), forward).unwrap();
    assert_eq!(a.fingerprint(), b.fingerprint());
    assert_eq!(a.nodes().collect::<Vec<_>>(), b.nodes().collect::<Vec<_>>());
    for k in keys(5000) {
        assert_eq!(a.owner(&k), b.owner(&k));
    }
}

#[test]
fn the_seed_decides_placement() {
    let plain = ring(5);
    let a = Ring::new(&RingConfig::with_secret(b"cluster secret"), nodes(5)).unwrap();
    let again = Ring::new(&RingConfig::with_secret(b"cluster secret"), nodes(5)).unwrap();
    let other = Ring::new(&RingConfig::with_secret(b"another secret"), nodes(5)).unwrap();
    assert_eq!(a.fingerprint(), again.fingerprint());
    assert_ne!(a.fingerprint(), plain.fingerprint());
    assert_ne!(a.fingerprint(), other.fingerprint());
    let mut moved = 0;
    for k in keys(10_000) {
        assert_eq!(a.owner(&k), again.owner(&k));
        if a.owner(&k) != other.owner(&k) {
            moved += 1;
        }
    }
    // Independent placements agree on about one key in five.
    assert!((7000..9000).contains(&moved), "{moved}");
}

#[test]
fn the_config_does_not_print_its_seed() {
    let cfg = RingConfig::with_secret(b"hush");
    let shown = format!("{cfg:?}");
    assert!(shown.contains("vnodes: 160"), "{shown}");
    assert!(!shown.contains("seed"), "{shown}");
    let r = Ring::new(&cfg, nodes(2)).unwrap();
    let shown = format!("{r:?}");
    assert!(shown.contains("points: 320"), "{shown}");
    assert!(!shown.contains("seed"), "{shown}");
}

#[test]
fn shares_add_up_to_one_and_match_the_keys() {
    let r = ring(5);
    let shares = r.shares();
    let sum: f64 = shares.iter().map(|(_, s)| s).sum();
    assert!((sum - 1.0).abs() < 1e-9, "{sum}");
    let n = 200_000;
    let mut counts = std::collections::HashMap::new();
    for k in keys(n) {
        *counts
            .entry(r.owner(&k).unwrap().to_string())
            .or_insert(0usize) += 1;
    }
    for (id, share) in shares {
        let seen = counts[id] as f64 / n as f64;
        // 200,000 keys put one standard error near 0.1 percentage points.
        assert!(
            (seen - share).abs() < 0.006,
            "{id}: {seen} keys, {share} of the circle"
        );
    }
}

/// With 160 virtual nodes a node's share has a relative standard deviation
/// near 1/sqrt(160), 8%. These bounds hold for the default seed and every
/// secret below; they are about 3.5 deviations wide, so a change that
/// breaks the spread (fewer points, a poor hash) fails them.
#[test]
fn virtual_nodes_spread_keys_evenly() {
    let mut worst = (f64::MAX, 0.0f64);
    let configs = std::iter::once(RingConfig::default())
        .chain((0..32).map(|i| RingConfig::with_secret(format!("secret {i}").as_bytes())));
    for cfg in configs {
        for n in [3, 5, 10] {
            let (lo, hi) = spread(&Ring::new(&cfg, nodes(n)).unwrap());
            worst = (worst.0.min(lo), worst.1.max(hi));
            assert!(
                lo > 0.72 && hi < 1.28,
                "{n} nodes: {lo:.3} to {hi:.3} of fair"
            );
        }
    }
    // And they are spent: some ring comes within 3 deviations.
    assert!(worst.0 < 0.85 || worst.1 > 1.15, "{worst:?}");
}

#[test]
fn more_virtual_nodes_spread_keys_more_evenly() {
    let few = RingConfig {
        vnodes: 4,
        ..RingConfig::default()
    };
    let many = RingConfig {
        vnodes: 1024,
        ..RingConfig::default()
    };
    let (flo, fhi) = spread(&Ring::new(&few, nodes(10)).unwrap());
    let (mlo, mhi) = spread(&Ring::new(&many, nodes(10)).unwrap());
    assert!(mhi - mlo < fhi - flo, "{mlo}..{mhi} against {flo}..{fhi}");
    assert!(mlo > 0.9 && mhi < 1.1, "{mlo}..{mhi}");
}

#[test]
fn weight_scales_a_nodes_share() {
    let r = Ring::new(
        &RingConfig::default(),
        [("small", 1), ("medium", 2), ("large", 4)],
    )
    .unwrap();
    assert_eq!(r.weight("medium"), Some(2));
    assert_eq!(r.weight("absent"), None);
    assert_eq!(r.points.len(), 160 * 7);
    let (lo, hi) = spread(&r);
    assert!(lo > 0.85 && hi < 1.15, "{lo}..{hi}");
}

#[test]
fn a_joining_node_takes_keys_only_for_itself() {
    let before = ring(5);
    let after = ring(6);
    let new_share = after
        .shares()
        .into_iter()
        .find(|(id, _)| *id == "node-5")
        .unwrap()
        .1;
    let n = 100_000;
    let mut moved = 0;
    for k in keys(n) {
        let (a, b) = (before.owner(&k).unwrap(), after.owner(&k).unwrap());
        if a != b {
            assert_eq!(b, "node-5", "a key moved from {a} to {b}");
            moved += 1;
        }
    }
    let moved = moved as f64 / n as f64;
    assert!(
        (moved - new_share).abs() < 0.01,
        "{moved} moved, {new_share} share"
    );
    assert!((moved - 1.0 / 6.0).abs() < 0.05, "{moved}");
}

#[test]
fn a_leaving_node_gives_up_only_its_own_keys_to_its_successor() {
    let before = ring(6);
    let after = Ring::new(
        &RingConfig::default(),
        nodes(6).into_iter().filter(|(id, _)| id != "node-2"),
    )
    .unwrap();
    for k in keys(50_000) {
        let a = before.owner(&k).unwrap();
        let b = after.owner(&k).unwrap();
        if a == "node-2" {
            // The second owner before is the owner after.
            assert_eq!(before.owners(&k, 2)[1], b);
        } else {
            assert_eq!(a, b);
        }
    }
}

#[test]
fn owners_are_distinct_and_start_with_the_owner() {
    let r = ring(5);
    for k in keys(2000) {
        let all = r.owners(&k, 5);
        assert_eq!(all.len(), 5);
        assert_eq!(Some(all[0]), r.owner(&k));
        assert_eq!(all.iter().collect::<HashSet<_>>().len(), 5);
        assert_eq!(r.owners(&k, 2), all[..2]);
        assert_eq!(r.owners(&k, 50), all);
        assert!(r.owners(&k, 0).is_empty());
    }
}

#[test]
fn nodes_are_listed_sorted() {
    let r = Ring::new(&RingConfig::default(), [("c", 1), ("a", 1), ("b", 1)]).unwrap();
    assert_eq!(r.nodes().collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_eq!(r.nodes().len(), 3);
    assert!(r.contains("b"));
    assert!(!r.contains("d"));
    assert_eq!(r.vnodes(), DEFAULT_VNODES);
}

#[test]
fn the_fingerprint_follows_the_membership() {
    let base = ring(4);
    assert_eq!(base.fingerprint(), ring(4).fingerprint());
    assert_ne!(base.fingerprint(), ring(5).fingerprint());
    assert_ne!(base.fingerprint(), ring(3).fingerprint());
    let mut heavier = nodes(4);
    heavier[0].1 = 2;
    let heavier = Ring::new(&RingConfig::default(), heavier).unwrap();
    assert_ne!(base.fingerprint(), heavier.fingerprint());
    let more_points = RingConfig {
        vnodes: 161,
        ..RingConfig::default()
    };
    assert_ne!(
        base.fingerprint(),
        Ring::new(&more_points, nodes(4)).unwrap().fingerprint()
    );
    // Ids are length-prefixed, so "ab"+"c" is not "a"+"bc".
    let x = Ring::new(&RingConfig::default(), [("ab", 1), ("c", 1)]).unwrap();
    let y = Ring::new(&RingConfig::default(), [("a", 1), ("bc", 1)]).unwrap();
    assert_ne!(x.fingerprint(), y.fingerprint());
}

#[test]
fn bad_rings_are_refused() {
    let cfg = RingConfig::default();
    let err = |r: Result<Ring, RingError>| r.unwrap_err();
    for vnodes in [0, MAX_VNODES + 1] {
        let cfg = RingConfig {
            vnodes,
            ..RingConfig::default()
        };
        let e = err(Ring::new(&cfg, nodes(1)));
        assert_eq!(e, RingError::Vnodes(vnodes));
        assert!(e.to_string().contains("between 1 and 1024"), "{e}");
    }
    let e = err(Ring::new(&cfg, [("", 1)]));
    assert_eq!(e, RingError::EmptyId);
    assert_eq!(e.to_string(), "a node id is empty");

    let long = "x".repeat(MAX_ID_LEN + 1);
    let e = err(Ring::new(&cfg, [(long.clone(), 1)]));
    assert_eq!(e, RingError::IdTooLong(long));
    assert_eq!(
        e.to_string(),
        "node id \"xxxxxxxxxxxxxxxx\"... is 256 bytes; the most is 255"
    );
    assert!(Ring::new(&cfg, [("y".repeat(MAX_ID_LEN), 1)]).is_ok());

    let e = err(Ring::new(&cfg, [("a", 1), ("b", 1), ("a", 2)]));
    assert_eq!(e, RingError::DuplicateId("a".into()));
    assert_eq!(e.to_string(), "node id \"a\" appears twice");

    for weight in [0, MAX_WEIGHT + 1] {
        let e = err(Ring::new(&cfg, [("a", weight)]));
        assert_eq!(
            e,
            RingError::Weight {
                id: "a".into(),
                weight
            }
        );
        assert!(e.to_string().contains("between 1 and 64"), "{e}");
    }

    let big = RingConfig {
        vnodes: MAX_VNODES,
        ..RingConfig::default()
    };
    let heavy: Vec<(String, u32)> = (0..17).map(|i| (format!("n{i}"), MAX_WEIGHT)).collect();
    let e = err(Ring::new(&big, heavy));
    assert_eq!(e, RingError::TooManyPoints(17 * 64 * 1024));
    assert_eq!(
        e.to_string(),
        "the nodes need 1114112 points on the ring; the most is 1048576"
    );
    let e: Box<dyn std::error::Error> = Box::new(RingError::EmptyId);
    assert!(e.source().is_none());
}

#[cfg(feature = "cluster")]
#[test]
fn swim_members_build_the_ring_until_they_are_dead() {
    use edgefront_core::cluster::swim::{Member, State};
    let member = |id: &str, state| Member {
        id: id.into(),
        addr: "127.0.0.1:7946".parse().unwrap(),
        meta: String::new(),
        state,
        incarnation: 1,
    };
    let members = [
        member("me", State::Alive),
        member("b", State::Alive),
        member("c", State::Suspect),
        member("d", State::Dead),
    ];
    let cfg = RingConfig::with_secret(b"s");
    let r = Ring::from_members(&cfg, &members).unwrap();
    assert_eq!(r.nodes().collect::<Vec<_>>(), ["b", "c", "me"]);
    let same = Ring::new(&cfg, [("me", 1), ("b", 1), ("c", 1)]).unwrap();
    assert_eq!(r.fingerprint(), same.fingerprint());
    let empty = member("", State::Alive);
    assert_eq!(
        Ring::from_members(&cfg, &[empty]).unwrap_err(),
        RingError::EmptyId
    );
}

fn node_ids() -> impl Strategy<Value = Vec<String>> {
    prop::collection::hash_set("[a-z0-9.:-]{1,12}", 1..12).prop_map(|s| s.into_iter().collect())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Joining moves keys only to the new node, and leaving moves only the
    /// leaver's keys, for any membership, seed and weights.
    #[test]
    fn membership_changes_move_only_the_keys_they_must(
        ids in node_ids(),
        joiner in "[A-Z]{1,8}",
        weights in prop::collection::vec(1u32..4, 12),
        secret in prop::collection::vec(any::<u8>(), 0..16),
        vnodes in 1u32..64,
        sample in prop::collection::vec(prop::collection::vec(any::<u8>(), 0..24), 200),
    ) {
        let cfg = RingConfig { vnodes, ..RingConfig::with_secret(&secret) };
        let members: Vec<(String, u32)> =
            ids.iter().cloned().zip(weights.iter().copied()).collect();
        let before = Ring::new(&cfg, members.clone()).unwrap();
        let mut grown = members.clone();
        grown.push((joiner.clone(), 2));
        let after = Ring::new(&cfg, grown).unwrap();
        let leaver = &ids[0];
        let shrunk = Ring::new(&cfg, members.iter().filter(|(id, _)| id != leaver).cloned()).unwrap();
        for k in &sample {
            let owner = before.owner(k).unwrap();
            let joined = after.owner(k).unwrap();
            prop_assert!(joined == owner || joined == joiner, "{owner} -> {joined}");
            match shrunk.owner(k) {
                Some(left) if owner == leaver => prop_assert_eq!(left, before.owners(k, 2)[1]),
                Some(left) => prop_assert_eq!(left, owner),
                None => prop_assert_eq!(ids.len(), 1),
            }
        }
    }
}
