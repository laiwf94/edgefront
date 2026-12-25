//! Where an object goes: weighted rendezvous hashing over the disks.
//!
//! Each disk has a seed, taken from its configured path, and a weight. For
//! a key, every disk draws a number from the key's hash and its seed, and
//! the disk with the best draw for its weight takes the key. This is
//! rendezvous (highest random weight) hashing with the weighted score of
//! Schindelhauer and Schomaker: disk `i` scores `w_i / -ln(u_i)` for its
//! draw `u_i` in (0, 1], so it wins a share of keys equal to its share of
//! the total weight.
//!
//! What follows from that:
//!
//! - **Adding a disk** moves only the keys the new disk wins, its share of
//!   the new total weight, and every one of them moves to the new disk.
//! - **Removing a disk**, or excluding a failed one
//!   ([`Placement::place_among`]), moves only the keys it held, spread
//!   over the others by weight. Excluding a disk places every key exactly
//!   where a set without that disk would.
//! - **Changing a weight** moves keys only to or from that disk.
//! - **The order disks are listed in does not matter**: a key's disk
//!   depends on the seeds and weights alone, so reordering the
//!   configuration moves nothing.
//!
//! The score is computed in integers so that it is the same on every
//! platform and release: `-log2(u)` comes from an exact fixed-point base-2
//! logarithm with 32 fractional bits, and two disks are compared by
//! cross-multiplying cost and weight in 128 bits, with no division and no
//! floating point. Placing a key costs one hash of the key plus, per disk,
//! a 64-bit mix and 32 widening multiplies.

use std::path::Path;

use super::key_hash;

/// Fractional bits of [`log2_fixed`].
const FRAC_BITS: u32 = 32;

/// One disk as placement sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Member {
    /// Identifies the disk independently of its position in the list.
    pub seed: u64,
    /// Its share of keys relative to the others; above zero.
    pub weight: u64,
}

/// Weighted rendezvous placement over up to 64 disks.
#[derive(Debug, Clone)]
pub struct Placement {
    members: Vec<Member>,
}

/// A disk's seed from its configured path: the path's components, so
/// `/data/d1`, `/data/d1/` and `/data//d1` name the same disk, hashed with
/// [`key_hash`]. The path is taken as written, not resolved, so a disk
/// keeps its keys when the mount behind a symlink changes.
pub fn seed_of(path: &Path) -> u64 {
    let normal: std::path::PathBuf = path.components().collect();
    key_hash(&normal.to_string_lossy())
}

/// The 64-bit finalizer of splitmix64.
fn mix(mut h: u64) -> u64 {
    h ^= h >> 30;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 27;
    h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
    h ^ (h >> 31)
}

/// `log2(x)` for `x >= 1` in fixed point with [`FRAC_BITS`] fractional
/// bits, rounded down. The integer part is the position of the top bit;
/// each fractional bit comes from squaring the mantissa, kept in [1, 2) as
/// a 64-bit fraction: a square of 2 or more means the bit is set.
pub fn log2_fixed(x: u64) -> u64 {
    debug_assert!(x >= 1);
    let int = 63 - u64::from(x.leading_zeros());
    // Mantissa in [2^63, 2^64), standing for [1, 2).
    let mut m = x << (63 - int);
    let mut frac = 0u64;
    for _ in 0..FRAC_BITS {
        let sq = (u128::from(m) * u128::from(m)) >> 63;
        frac <<= 1;
        if sq >> 64 != 0 {
            frac |= 1;
            m = (sq >> 1) as u64;
        } else {
            m = sq as u64;
        }
    }
    (int << FRAC_BITS) | frac
}

/// `-log2(u)` of the draw `u = x / 2^63` for the disk's 64-bit mix `h`,
/// with `x` its top 63 bits plus one, so `u` is in (0, 1] and the cost in
/// [0, 63] in fixed point. A smaller cost is a better draw.
fn cost(h: u64) -> u64 {
    let x = (h >> 1) + 1;
    (63 << FRAC_BITS) - log2_fixed(x)
}

impl Placement {
    /// Placement over `members`, in the order their positions are
    /// returned. Panics on more than 64 members or a zero weight, which
    /// the disk set refuses before it gets here.
    pub fn new(members: Vec<Member>) -> Self {
        assert!(members.len() <= 64, "at most 64 disks");
        assert!(members.iter().all(|m| m.weight > 0), "weights above zero");
        Placement { members }
    }

    /// The members, in the order given.
    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// The position of the disk `key` goes to, or `None` with no disks.
    pub fn place(&self, key: &str) -> Option<usize> {
        self.place_among(key, u64::MAX)
    }

    /// As [`Placement::place`] among the disks whose bit is set in
    /// `eligible` (bit `i` for position `i`), or `None` if there are none.
    /// A key goes where it would in a set of only those disks.
    pub fn place_among(&self, key: &str, eligible: u64) -> Option<usize> {
        self.place_hash(key_hash(key), eligible)
    }

    /// As [`Placement::place_among`] for a key already hashed with
    /// [`key_hash`].
    pub fn place_hash(&self, key_hash: u64, eligible: u64) -> Option<usize> {
        // (position, cost, weight, seed) of the best disk so far.
        let mut best: Option<(usize, u64, u64, u64)> = None;
        for (i, m) in self.members.iter().enumerate() {
            if eligible >> i & 1 == 0 {
                continue;
            }
            let c = cost(mix(key_hash ^ m.seed));
            let better = match best {
                None => true,
                Some((_, bc, bw, bs)) => {
                    // c / w < bc / bw, cross-multiplied: costs are below
                    // 2^38 and weights below 2^64, so neither side
                    // overflows 128 bits.
                    let lhs = u128::from(c) * u128::from(bw);
                    let rhs = u128::from(bc) * u128::from(m.weight);
                    // An exact tie goes to the lower seed, so the order
                    // the disks are listed in never decides.
                    lhs < rhs || (lhs == rhs && m.seed < bs)
                }
            };
            if better {
                best = Some((i, c, m.weight, m.seed));
            }
        }
        best.map(|(i, ..)| i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn members(weights: &[u64]) -> Vec<Member> {
        weights
            .iter()
            .enumerate()
            .map(|(i, &weight)| Member {
                seed: seed_of(Path::new(&format!("/srv/disk{i}"))),
                weight,
            })
            .collect()
    }

    fn keys(n: usize, salt: u64) -> impl Iterator<Item = String> {
        (0..n).map(move |i| format!("h{salt}/object-{i}"))
    }

    /// The largest deviation from `n * p` a fair count passes: seven
    /// standard deviations of the binomial, plus one for rounding.
    fn slack(n: usize, p: f64) -> f64 {
        7.0 * (n as f64 * p * (1.0 - p)).sqrt() + 1.0
    }

    #[test]
    fn log2_fixed_is_exact_on_powers_and_close_elsewhere() {
        for k in 0..64 {
            assert_eq!(log2_fixed(1 << k), k << FRAC_BITS);
        }
        let one = f64::from(1u32 << 16) * f64::from(1u32 << 16);
        for x in [3u64, 5, 10, 1000, 123_456_789, u64::MAX, (1 << 63) + 1] {
            let got = log2_fixed(x) as f64 / one;
            let want = (x as f64).log2();
            assert!((got - want).abs() < 1e-8, "{x}: {got} vs {want}");
        }
        // Rounded down, never up.
        assert_eq!(log2_fixed(u64::MAX), (64 << FRAC_BITS) - 1);
        // Pinned: placement after a restart or an upgrade depends on these.
        assert_eq!(log2_fixed(3), 0x1_95c0_1a39);
        assert_eq!(log2_fixed(10), 0x3_5269_e12f);
    }

    #[test]
    fn costs_cover_the_whole_range() {
        assert_eq!(cost(u64::MAX), 0);
        assert_eq!(cost(0), 63 << FRAC_BITS);
        assert!(cost(1 << 62) > cost(1 << 63));
    }

    #[test]
    fn seeds_follow_the_path_as_written() {
        let a = seed_of(Path::new("/data/d1"));
        assert_eq!(a, seed_of(Path::new("/data/d1/")));
        assert_eq!(a, seed_of(Path::new("/data//d1")));
        assert_eq!(a, seed_of(Path::new("/data/./d1")));
        assert_ne!(a, seed_of(Path::new("/data/d2")));
        assert_ne!(a, seed_of(Path::new("data/d1")));
    }

    #[test]
    fn placement_is_pinned() {
        // Pinned: a restart or an upgrade must place these keys where they
        // were. A float reference (w / -ln u, in Python) agrees.
        let p = Placement::new(members(&[1, 1, 1, 1]));
        let got: Vec<usize> = ["h/a", "h/b", "h/c", "h/d", "h/e", "h/f", "h/g", "h/h"]
            .iter()
            .map(|k| p.place(k).unwrap())
            .collect();
        assert_eq!(got, PINNED);
    }

    const PINNED: [usize; 8] = [0, 3, 3, 0, 3, 2, 3, 3];

    #[test]
    fn weights_1_1_1_3_hold_within_3_percent() {
        // Pinned seeds (fixed paths), so this holds on every run: 60,000
        // keys over weights 1:1:1:3 land a sixth, a sixth, a sixth and a
        // half, each within 3%.
        let p = Placement::new(members(&[1, 1, 1, 3]));
        let mut counts = [0usize; 4];
        let n = 60_000;
        for i in 0..n {
            counts[p.place(&format!("h/object-{i}")).unwrap()] += 1;
        }
        for (i, want) in [n / 6, n / 6, n / 6, n / 2].into_iter().enumerate() {
            let off = counts[i].abs_diff(want) as f64 / want as f64;
            assert!(off < 0.03, "disk {i}: {} of {want}", counts[i]);
        }
    }

    #[test]
    fn nothing_to_place_on() {
        let p = Placement::new(Vec::new());
        assert_eq!(p.place("h/a"), None);
        let p = Placement::new(members(&[1, 2]));
        assert_eq!(p.place_among("h/a", 0), None);
        assert_eq!(p.place_among("h/a", 0b10), Some(1));
        assert_eq!(p.members().len(), 2);
    }

    #[test]
    fn four_equal_disks_hold_even_bytes_within_five_percent() {
        // Done-when for week 10: a node with four disks spreads objects
        // within 5% of even by bytes. Sizes are log-uniform from 1 KiB to
        // 4 MiB, as a mixed web and media cache sees.
        let p = Placement::new(members(&[1 << 40; 4]));
        let mut bytes = [0u64; 4];
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        for key in keys(200_000, 7) {
            state = mix(state.wrapping_add(0x9e37_79b9_7f4a_7c15));
            let size = 1024u64 << (state % 13);
            let size = size + (state >> 32) % size;
            bytes[p.place(&key).unwrap()] += size;
        }
        let even = bytes.iter().sum::<u64>() as f64 / 4.0;
        for (d, &b) in bytes.iter().enumerate() {
            let off = (b as f64 - even).abs() / even;
            assert!(off < 0.05, "disk {d}: {b} bytes, {:.2}% off", off * 100.0);
        }
    }

    /// Inverse of `x ^= x >> s` on 64 bits.
    fn unshift(x: u64, s: u32) -> u64 {
        let mut y = x;
        for _ in 0..64 / s {
            y = x ^ (y >> s);
        }
        y
    }

    /// Multiplicative inverse of an odd number mod 2^64 (Newton).
    fn inverse(a: u64) -> u64 {
        let mut x = a;
        for _ in 0..6 {
            x = x.wrapping_mul(2u64.wrapping_sub(a.wrapping_mul(x)));
        }
        x
    }

    /// The `h` with `mix(h) == out`.
    fn unmix(out: u64) -> u64 {
        let mut h = unshift(out, 31);
        h = h.wrapping_mul(inverse(0x94d0_49bb_1331_11eb));
        h = unshift(h, 27);
        h = h.wrapping_mul(inverse(0xbf58_476d_1ce4_e5b9));
        unshift(h, 30)
    }

    #[test]
    fn exact_ties_go_to_the_lower_seed_whatever_the_order() {
        // Seeds chosen so that both disks draw the best cost, zero, for
        // one key: an exact tie at any weights.
        let key = "h/tie";
        let h = key_hash(key);
        let (s1, s2) = (h ^ unmix(u64::MAX), h ^ unmix(u64::MAX - 1));
        assert_eq!(mix(h ^ s1), u64::MAX);
        assert_eq!(cost(mix(h ^ s1)), 0);
        assert_eq!(cost(mix(h ^ s2)), 0);
        let (lo, hi) = (s1.min(s2), s1.max(s2));
        for w in [(1, 1), (1, 9), (9, 1)] {
            let a = Member {
                seed: lo,
                weight: w.0,
            };
            let b = Member {
                seed: hi,
                weight: w.1,
            };
            assert_eq!(Placement::new(vec![a, b]).place(key), Some(0));
            assert_eq!(Placement::new(vec![b, a]).place(key), Some(1));
        }
    }

    fn weights() -> impl Strategy<Value = Vec<u64>> {
        proptest::collection::vec(1u64..=100, 1..=8)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(48))]

        /// Each disk's share of keys is its share of the weight.
        #[test]
        fn shares_follow_weights(ws in weights(), salt in any::<u64>()) {
            let p = Placement::new(members(&ws));
            let n = 20_000;
            let mut counts = vec![0usize; ws.len()];
            for k in keys(n, salt) {
                counts[p.place(&k).unwrap()] += 1;
            }
            let total: u64 = ws.iter().sum();
            for (d, &c) in counts.iter().enumerate() {
                let share = ws[d] as f64 / total as f64;
                let want = n as f64 * share;
                prop_assert!(
                    (c as f64 - want).abs() <= slack(n, share),
                    "disk {} of weights {:?}: {} keys, {:.0} expected", d, ws, c, want
                );
            }
        }

        /// Adding a disk moves keys only to the new disk, and moves its
        /// share of the new total.
        #[test]
        fn adding_a_disk_moves_only_its_share_to_it(
            ws in weights(),
            added in 1u64..=100,
            salt in any::<u64>(),
        ) {
            prop_assume!(ws.len() < 8);
            let before = Placement::new(members(&ws));
            let mut grown = ws.clone();
            grown.push(added);
            let after = Placement::new(members(&grown));
            let n = 20_000;
            let mut moved = 0;
            for k in keys(n, salt) {
                let (a, b) = (before.place(&k).unwrap(), after.place(&k).unwrap());
                if a != b {
                    prop_assert_eq!(b, ws.len());
                    moved += 1;
                }
            }
            let share = added as f64 / grown.iter().sum::<u64>() as f64;
            let want = n as f64 * share;
            prop_assert!(
                (moved as f64 - want).abs() <= slack(n, share),
                "{} moved, {:.0} expected", moved, want
            );
        }

        /// Removing a disk moves only its keys; excluding it is the same
        /// as removing it.
        #[test]
        fn removing_or_excluding_a_disk_moves_only_its_keys(
            ws in weights(),
            pick in any::<prop::sample::Index>(),
            salt in any::<u64>(),
        ) {
            prop_assume!(ws.len() > 1);
            let gone = pick.index(ws.len());
            let all = members(&ws);
            let full = Placement::new(all.clone());
            let mut rest = all.clone();
            rest.remove(gone);
            let smaller = Placement::new(rest);
            let eligible = !(1u64 << gone);
            for k in keys(5_000, salt) {
                let was = full.place(&k).unwrap();
                let now = smaller.place(&k).unwrap();
                // Positions after `gone` shift down by one in `smaller`.
                let now = if now >= gone { now + 1 } else { now };
                if was != gone {
                    prop_assert_eq!(now, was);
                }
                prop_assert_ne!(now, gone);
                prop_assert_eq!(full.place_among(&k, eligible), Some(now));
            }
        }

        /// Raising one disk's weight moves keys only to it; lowering it
        /// moves keys only away from it.
        #[test]
        fn a_weight_change_moves_keys_only_to_or_from_that_disk(
            ws in weights(),
            pick in any::<prop::sample::Index>(),
            new_weight in 1u64..=100,
            salt in any::<u64>(),
        ) {
            let d = pick.index(ws.len());
            let before = Placement::new(members(&ws));
            let mut changed = ws.clone();
            changed[d] = new_weight;
            let after = Placement::new(members(&changed));
            for k in keys(5_000, salt) {
                let (a, b) = (before.place(&k).unwrap(), after.place(&k).unwrap());
                if a == b {
                    continue;
                }
                if new_weight > ws[d] {
                    prop_assert_eq!(b, d);
                } else {
                    prop_assert_eq!(a, d);
                }
            }
        }

        /// The order disks are listed in does not change where a key goes.
        #[test]
        fn listing_order_does_not_matter(
            ws in weights(),
            shuffle in any::<u64>(),
            salt in any::<u64>(),
        ) {
            let all = members(&ws);
            let mut order: Vec<usize> = (0..all.len()).collect();
            // A Fisher-Yates shuffle driven by `shuffle`.
            let mut s = shuffle;
            for i in (1..order.len()).rev() {
                s = mix(s.wrapping_add(i as u64));
                order.swap(i, (s % (i as u64 + 1)) as usize);
            }
            let p = Placement::new(all.clone());
            let q = Placement::new(order.iter().map(|&i| all[i]).collect());
            for k in keys(2_000, salt) {
                let a = p.place(&k).unwrap();
                let b = order[q.place(&k).unwrap()];
                prop_assert_eq!(a, b);
            }
        }
    }
}
