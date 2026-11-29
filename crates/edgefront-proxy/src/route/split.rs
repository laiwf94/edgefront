//! Weighted cluster splits and sticky canary cohorts.
//!
//! A [`Split`] sends a route's requests to several clusters in proportion
//! to their weights, as Envoy's `weighted_clusters` does. Each request is
//! given a *bucket* in `0..total_weight`, and the clusters own consecutive
//! ranges of buckets in config order: with `stable: 95, canary: 5` buckets
//! `0..95` go to `stable` and `95..100` to `canary`.
//!
//! Where the bucket comes from decides whether a client stays put:
//!
//! - **Sticky cohorts.** With a [`CohortKey`] (a header, a cookie or the
//!   client address) the bucket is a hash of the key's value, so every
//!   request carrying the same value lands on the same cluster, on every
//!   node and after every config reload that keeps the weights. The hash is
//!   seeded with the split's salt, so two experiments with different salts
//!   draw independent cohorts instead of putting the same clients into
//!   every canary.
//! - **Random.** Without a key, or when a request does not carry it, the
//!   bucket is a uniform draw, so the shares still hold but a client may
//!   move between clusters from one request to the next.
//!
//! Buckets are scaled from the 64-bit hash with Lemire's multiply-shift,
//! which keeps the order of hashes: a key whose hash is below another's
//! never gets a later bucket. Together with ranges laid out in config
//! order this makes rollouts **monotone**: growing the *last* cluster's
//! weight at the expense of the ones before it (a canary listed last going
//! from 1% to 50%) only ever moves clients *into* the canary, never out,
//! because the canary's range starts at a fraction of the total that can
//! only fall. The proptests check exactly that.
//!
//! As in Envoy, the weights of one split add up to at most `u32::MAX`.

use std::fmt;
use std::net::IpAddr;

use http::header::{COOKIE, HeaderMap, HeaderName};

use crate::balancer::maglev::hash_key;
use crate::balancer::rng::Rng;

/// The most clusters one split may have; far more than any rollout needs.
pub const MAX_CLUSTERS: usize = 256;

/// A split that could not be built from its config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SplitError(String);

impl fmt::Display for SplitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SplitError {}

/// What keeps a client in its cohort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CohortKey {
    /// The first value of a request header, such as `x-user-id`. An empty
    /// value counts as missing.
    Header(HeaderName),
    /// The value of a cookie, by its case-sensitive name, from any `Cookie`
    /// header (HTTP/2 clients may send several). Surrounding double quotes
    /// are dropped; an empty value counts as missing.
    Cookie(Box<str>),
    /// The client's IP address. An IPv4-mapped IPv6 address is the same
    /// client as its IPv4 form, so both land in one cohort.
    ClientAddress,
}

impl CohortKey {
    /// The key's value for a request, or `None` when the request does not
    /// carry it. `out` is scratch space for an address's bytes.
    fn value<'a>(
        &self,
        headers: &'a HeaderMap,
        client: Option<IpAddr>,
        out: &'a mut [u8; 16],
    ) -> Option<&'a [u8]> {
        match self {
            CohortKey::Header(name) => headers
                .get(name)
                .map(|v| v.as_bytes())
                .filter(|v| !v.is_empty()),
            CohortKey::Cookie(name) => cookie(headers, name.as_bytes()),
            CohortKey::ClientAddress => match client?.to_canonical() {
                IpAddr::V4(a) => {
                    out[..4].copy_from_slice(&a.octets());
                    Some(&out[..4])
                }
                IpAddr::V6(a) => {
                    *out = a.octets();
                    Some(&out[..])
                }
            },
        }
    }
}

/// The value of cookie `name` from the request's `Cookie` headers, without
/// surrounding double quotes, or `None` when it is missing or empty. Pairs
/// are split on `;` with optional whitespace (RFC 6265 section 5.4); the
/// first pair with the name wins, as in most servers' cookie parsers.
pub fn cookie<'a>(headers: &'a HeaderMap, name: &[u8]) -> Option<&'a [u8]> {
    headers
        .get_all(COOKIE)
        .iter()
        .flat_map(|h| h.as_bytes().split(|&b| b == b';'))
        .find_map(|pair| {
            let pair = pair.trim_ascii();
            let eq = pair.iter().position(|&b| b == b'=')?;
            (pair[..eq].trim_ascii() == name).then(|| {
                let v = pair[eq + 1..].trim_ascii();
                match v {
                    [b'"', inner @ .., b'"'] => inner,
                    v => v,
                }
            })
        })
        .filter(|v| !v.is_empty())
}

/// How a request's cluster was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// From the hash of the cohort key: the client keeps this cluster.
    Sticky,
    /// From a random draw: there was no cohort key, or the request did not
    /// carry it.
    Random,
}

/// A weighted split of a route's traffic between clusters, immutable and
/// safe to share between threads. `T` is what a cluster is: a name, an
/// index, or the cluster itself.
#[derive(Debug, Clone)]
pub struct Split<T> {
    targets: Box<[T]>,
    weights: Box<[u32]>,
    /// The exclusive end of each cluster's bucket range, ascending.
    ends: Box<[u64]>,
    key: Option<CohortKey>,
    /// Prepended, with a zero byte, to every key before hashing.
    salt: Box<[u8]>,
}

impl<T> Split<T> {
    /// A split over `(cluster, weight)` pairs in config order. Weights may
    /// be zero (a canary not yet started) but must not all be. `key` makes
    /// cohorts sticky; `salt` (often the route's name) keeps one split's
    /// cohorts independent of another's.
    pub fn new<I>(clusters: I, key: Option<CohortKey>, salt: &str) -> Result<Self, SplitError>
    where
        I: IntoIterator<Item = (T, u32)>,
    {
        let (targets, weights): (Vec<T>, Vec<u32>) = clusters.into_iter().unzip();
        if targets.is_empty() {
            return Err(SplitError("a split needs at least one cluster".into()));
        }
        if targets.len() > MAX_CLUSTERS {
            return Err(SplitError(format!(
                "a split has {} clusters, more than the {MAX_CLUSTERS} allowed",
                targets.len()
            )));
        }
        if let Some(CohortKey::Cookie(name)) = &key
            && (name.is_empty() || name.bytes().any(|b| b == b'=' || b == b';' || b <= b' '))
        {
            return Err(SplitError(format!("{name:?} is not a cookie name")));
        }
        // At most 256 weights of u32::MAX: no overflow in u64.
        let ends: Vec<u64> = weights
            .iter()
            .scan(0u64, |sum, &w| {
                *sum += u64::from(w);
                Some(*sum)
            })
            .collect();
        match ends.last().copied() {
            Some(0) => return Err(SplitError("a split's weights add up to zero".into())),
            Some(t) if t > u64::from(u32::MAX) => {
                return Err(SplitError(format!(
                    "a split's weights add up to {t}, more than {}",
                    u32::MAX
                )));
            }
            _ => {}
        }
        Ok(Self {
            targets: targets.into(),
            weights: weights.into(),
            ends: ends.into(),
            key,
            salt: salt.as_bytes().into(),
        })
    }

    /// The sum of the weights: the number of buckets.
    pub fn total_weight(&self) -> u64 {
        // Never empty, by construction.
        self.ends[self.ends.len() - 1]
    }

    /// The clusters and their weights, in config order.
    pub fn clusters(&self) -> impl Iterator<Item = (&T, u32)> {
        self.targets.iter().zip(self.weights.iter().copied())
    }

    /// The cohort key, if cohorts are sticky.
    pub fn cohort_key(&self) -> Option<&CohortKey> {
        self.key.as_ref()
    }

    /// The salted 64-bit hash of a cohort key's value.
    pub fn hash(&self, value: &[u8]) -> u64 {
        if self.salt.is_empty() {
            return hash_key(value);
        }
        let mut buf = Vec::with_capacity(self.salt.len() + 1 + value.len());
        buf.extend_from_slice(&self.salt);
        buf.push(0);
        buf.extend_from_slice(value);
        hash_key(&buf)
    }

    /// The bucket in `0..total_weight` of a 64-bit hash or draw.
    pub fn bucket(&self, hash: u64) -> u64 {
        // The high word of the product is below the total, so it fits.
        ((u128::from(hash) * u128::from(self.total_weight())) >> 64) as u64
    }

    /// The index of the cluster that owns `bucket`.
    ///
    /// # Panics
    ///
    /// If `bucket` is not below [`Split::total_weight`].
    pub fn index_of_bucket(&self, bucket: u64) -> usize {
        assert!(bucket < self.total_weight(), "bucket {bucket} out of range");
        // The first range that ends past the bucket; a zero-weight cluster
        // ends where the one before it does, so it never owns a bucket.
        self.ends.partition_point(|&end| end <= bucket)
    }

    /// The cluster a cohort key's value is sticky to.
    pub fn for_key(&self, value: &[u8]) -> &T {
        &self.targets[self.index_of_bucket(self.bucket(self.hash(value)))]
    }

    /// The index of the cluster for a request, and how it was chosen.
    /// `client` is the client's address, for [`CohortKey::ClientAddress`];
    /// `rng` draws the bucket when there is no key to hash.
    pub fn pick_index(
        &self,
        headers: &HeaderMap,
        client: Option<IpAddr>,
        rng: &dyn Rng,
    ) -> (usize, Pick) {
        if self.targets.len() == 1 {
            return (
                0,
                if self.key.is_some() {
                    Pick::Sticky
                } else {
                    Pick::Random
                },
            );
        }
        let mut scratch = [0u8; 16];
        let sticky = self
            .key
            .as_ref()
            .and_then(|k| k.value(headers, client, &mut scratch))
            .map(|v| self.bucket(self.hash(v)));
        match sticky {
            Some(bucket) => (self.index_of_bucket(bucket), Pick::Sticky),
            None => {
                // The total fits a u32, so it fits a usize and back.
                let bucket = rng.below(self.total_weight() as usize) as u64;
                (self.index_of_bucket(bucket), Pick::Random)
            }
        }
    }

    /// The cluster for a request; see [`Split::pick_index`].
    pub fn pick(&self, headers: &HeaderMap, client: Option<IpAddr>, rng: &dyn Rng) -> (&T, Pick) {
        let (i, how) = self.pick_index(headers, client, rng);
        (&self.targets[i], how)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::balancer::rng::{Rng, SplitMix64};
    use http::HeaderValue;
    use proptest::prelude::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    const REQUESTS: usize = 100_000;

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (n, v) in pairs {
            map.append(
                HeaderName::from_bytes(n.as_bytes()).unwrap(),
                HeaderValue::from_str(v).unwrap(),
            );
        }
        map
    }

    fn user(i: usize) -> HeaderMap {
        headers(&[("x-user", &format!("user-{i}"))])
    }

    fn header_key() -> Option<CohortKey> {
        Some(CohortKey::Header(HeaderName::from_static("x-user")))
    }

    /// Counts picks per cluster index over `REQUESTS` requests.
    fn counts(split: &Split<&str>, req: impl Fn(usize) -> HeaderMap, rng: &dyn Rng) -> Vec<usize> {
        let mut n = vec![0; split.targets.len()];
        for i in 0..REQUESTS {
            n[split.pick_index(&req(i), None, rng).0] += 1;
        }
        n
    }

    /// Asserts each share is within one percentage point of its weight.
    fn assert_shares(split: &Split<&str>, got: &[usize], what: &str) {
        let total = split.total_weight() as f64;
        for ((name, w), &n) in split.clusters().zip(got) {
            let want = f64::from(w) / total;
            let share = n as f64 / REQUESTS as f64;
            assert!(
                (share - want).abs() <= 0.01,
                "{what}: {name} got {share:.4} of traffic, want {want:.4} within 0.01 ({got:?})"
            );
        }
    }

    const WEIGHTS: &[&[u32]] = &[
        &[99, 1],
        &[95, 5],
        &[90, 10],
        &[50, 50],
        &[20, 30, 50],
        &[1, 1, 1, 1],
        &[9_999, 1],
        &[700, 0, 300],
        &[u32::MAX - 1, 1],
        &[u32::MAX / 2, u32::MAX / 2],
    ];

    fn split_of(weights: &[u32], key: Option<CohortKey>, salt: &str) -> Split<&'static str> {
        const NAMES: [&str; 4] = ["a", "b", "c", "d"];
        Split::new(
            NAMES.iter().copied().zip(weights.iter().copied()),
            key,
            salt,
        )
        .unwrap()
    }

    #[test]
    fn sticky_shares_hold_within_one_point_over_100k_clients() {
        let rng = SplitMix64::new(1);
        for weights in WEIGHTS {
            let split = split_of(weights, header_key(), "route-1");
            let got = counts(&split, user, &rng);
            assert_shares(&split, &got, &format!("sticky {weights:?}"));
        }
    }

    #[test]
    fn random_shares_hold_within_one_point_over_100k_requests() {
        let rng = SplitMix64::new(7);
        for weights in WEIGHTS {
            for key in [None, header_key()] {
                // With a key that no request carries, every pick is random.
                let split = split_of(weights, key, "");
                let got = counts(&split, |_| HeaderMap::new(), &rng);
                assert_shares(&split, &got, &format!("random {weights:?}"));
            }
        }
    }

    #[test]
    fn client_address_shares_hold_over_sequential_addresses() {
        // Sequential addresses are the hardest case for a weak hash.
        let split = split_of(&[90, 10], Some(CohortKey::ClientAddress), "");
        let rng = SplitMix64::new(3);
        let mut got = vec![0; 2];
        for i in 0..REQUESTS as u32 {
            let ip = IpAddr::V4(Ipv4Addr::from(0x0a00_0000 + i));
            got[split.pick_index(&HeaderMap::new(), Some(ip), &rng).0] += 1;
        }
        assert_shares(&split, &got, "client address");
    }

    #[test]
    fn a_cohort_key_keeps_its_cluster() {
        let rng = SplitMix64::new(11);
        let split = split_of(&[50, 50], header_key(), "exp");
        // Rebuilt from the same config, as after a reload or on another node.
        let again = split_of(&[50, 50], header_key(), "exp");
        for i in 0..2_000 {
            let req = user(i);
            let (first, how) = split.pick(&req, None, &rng);
            assert_eq!(how, Pick::Sticky);
            for _ in 0..5 {
                assert_eq!(split.pick(&req, None, &rng).0, first, "user-{i} moved");
            }
            assert_eq!(
                again.pick(&req, None, &rng).0,
                first,
                "user-{i} moved on rebuild"
            );
            assert_eq!(split.for_key(format!("user-{i}").as_bytes()), first);
        }
    }

    #[test]
    fn random_picks_move_between_clusters() {
        let split = split_of(&[50, 50], None, "");
        let rng = SplitMix64::new(5);
        let picks: Vec<_> = (0..64).map(|_| split.pick(&user(1), None, &rng)).collect();
        assert!(picks.iter().all(|&(_, how)| how == Pick::Random));
        assert!(picks.iter().any(|&(t, _)| t == &"a"));
        assert!(picks.iter().any(|&(t, _)| t == &"b"));
    }

    #[test]
    fn rollout_from_1_to_50_percent_only_moves_clients_into_the_canary() {
        let key = Some(CohortKey::Cookie("uid".into()));
        let steps = [0u32, 1, 2, 5, 10, 25, 50];
        let mut in_canary = vec![false; 20_000];
        for pct in steps {
            let split =
                Split::new([("stable", 100 - pct), ("canary", pct)], key.clone(), "r").unwrap();
            let mut n = 0;
            for (i, was) in in_canary.iter_mut().enumerate() {
                let req = headers(&[("cookie", &format!("theme=dark; uid={i}"))]);
                let now = *split.pick(&req, None, &SplitMix64::new(0)).0 == "canary";
                assert!(!*was || now, "uid {i} left the canary at {pct}%");
                *was = now;
                n += usize::from(now);
            }
            let share = n as f64 / in_canary.len() as f64;
            assert!(
                (share - f64::from(pct) / 100.0).abs() <= 0.01,
                "{pct}% canary got {share:.4}"
            );
        }
    }

    #[test]
    fn salts_draw_independent_cohorts() {
        let a = split_of(&[50, 50], header_key(), "exp-a");
        let b = split_of(&[50, 50], header_key(), "exp-b");
        let same = (0..REQUESTS)
            .filter(|i| {
                let k = format!("user-{i}");
                a.for_key(k.as_bytes()) == b.for_key(k.as_bytes())
            })
            .count();
        let share = same as f64 / REQUESTS as f64;
        // Independent halves agree half the time.
        assert!(
            (share - 0.5).abs() <= 0.01,
            "salted cohorts agree {share:.4}"
        );
    }

    #[test]
    fn missing_or_empty_keys_fall_back_to_random() {
        let rng = SplitMix64::new(2);
        let by_header = split_of(&[1, 1], header_key(), "");
        let by_cookie = split_of(&[1, 1], Some(CohortKey::Cookie("uid".into())), "");
        let by_addr = split_of(&[1, 1], Some(CohortKey::ClientAddress), "");
        let empty = HeaderMap::new();
        assert_eq!(by_header.pick(&empty, None, &rng).1, Pick::Random);
        assert_eq!(
            by_header.pick(&headers(&[("x-user", "")]), None, &rng).1,
            Pick::Random
        );
        assert_eq!(by_header.pick(&user(1), None, &rng).1, Pick::Sticky);
        let cases = [
            ("uid=", Pick::Random),
            ("uid=\"\"", Pick::Random),
            ("other=1", Pick::Random),
            ("uid=7", Pick::Sticky),
        ];
        for (c, want) in cases {
            let got = by_cookie.pick(&headers(&[("cookie", c)]), None, &rng).1;
            assert_eq!(got, want, "cookie {c:?}");
        }
        assert_eq!(by_addr.pick(&empty, None, &rng).1, Pick::Random);
        let ip = Some(IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!(by_addr.pick(&empty, ip, &rng).1, Pick::Sticky);
    }

    #[test]
    fn cookie_parsing() {
        // (Cookie headers, name, want)
        let cases: &[(&[&str], &str, Option<&str>)] = &[
            (&["uid=42"], "uid", Some("42")),
            (&["a=1; uid=42; b=2"], "uid", Some("42")),
            (&["a=1;uid=42"], "uid", Some("42")),
            (&["  uid = 42  "], "uid", Some("42")),
            (&["uid=\"42\""], "uid", Some("42")),
            (&["uid=\"42"], "uid", Some("\"42")),
            (&["uid=4=2"], "uid", Some("4=2")),
            (&["UID=42"], "uid", None),
            (&["xuid=42"], "uid", None),
            (&["uid"], "uid", None),
            (&["uid="], "uid", None),
            (&["a=1", "uid=42"], "uid", Some("42")),
            (&["uid=1; uid=2"], "uid", Some("1")),
            (&["uid=; uid=2"], "uid", None),
            (&[""], "uid", None),
            (&[], "uid", None),
        ];
        for (hs, name, want) in cases {
            let pairs: Vec<_> = hs.iter().map(|v| ("cookie", *v)).collect();
            let map = headers(&pairs);
            let got = cookie(&map, name.as_bytes()).map(|v| std::str::from_utf8(v).unwrap());
            assert_eq!(got, *want, "cookie {hs:?} name {name}");
        }
    }

    #[test]
    fn header_key_uses_the_first_value() {
        let split = split_of(&[1, 1, 1, 1], header_key(), "");
        let rng = SplitMix64::new(0);
        for i in 0..200 {
            let v = format!("u{i}");
            let req = headers(&[("x-user", &v), ("x-user", "other")]);
            assert_eq!(split.pick(&req, None, &rng).0, split.for_key(v.as_bytes()));
        }
    }

    #[test]
    fn ipv4_mapped_addresses_share_a_cohort_with_ipv4() {
        let split = split_of(&[1, 1, 1, 1], Some(CohortKey::ClientAddress), "");
        let rng = SplitMix64::new(0);
        let none = HeaderMap::new();
        for i in 0..500u32 {
            let v4 = Ipv4Addr::from(0xc000_0200 + i);
            let a = split.pick(&none, Some(IpAddr::V4(v4)), &rng).0;
            let b = split
                .pick(&none, Some(IpAddr::V6(v4.to_ipv6_mapped())), &rng)
                .0;
            assert_eq!(a, b, "{v4}");
            assert_eq!(a, split.for_key(&v4.octets()));
        }
        let v6 = Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, 1);
        let got = split.pick(&none, Some(IpAddr::V6(v6)), &rng).0;
        assert_eq!(got, split.for_key(&v6.octets()));
    }

    #[test]
    fn zero_weight_clusters_get_nothing() {
        let split = split_of(&[0, 5, 0, 5], header_key(), "");
        let rng = SplitMix64::new(9);
        let got = counts(&split, user, &rng);
        assert_eq!((got[0], got[2]), (0, 0), "{got:?}");
        let got = counts(&split, |_| HeaderMap::new(), &rng);
        assert_eq!((got[0], got[2]), (0, 0), "{got:?}");
    }

    #[test]
    fn buckets_map_to_ranges_in_config_order() {
        let split = split_of(&[3, 0, 2], None, "");
        assert_eq!(split.total_weight(), 5);
        let owners: Vec<_> = (0..5).map(|b| split.index_of_bucket(b)).collect();
        assert_eq!(owners, [0, 0, 0, 2, 2]);
        assert_eq!(split.bucket(0), 0);
        assert_eq!(split.bucket(u64::MAX), 4);
        // Bucket 3 starts at 3/5 of the hash range.
        assert_eq!(split.bucket(u64::MAX / 5 * 3), 2);
        assert_eq!(split.bucket(u64::MAX / 5 * 3 + 1), 3);
    }

    #[test]
    #[should_panic(expected = "out of range")]
    fn bucket_past_the_total_panics() {
        split_of(&[1, 1], None, "").index_of_bucket(2);
    }

    #[test]
    fn single_cluster_takes_everything() {
        let split = Split::new([("only", 1)], header_key(), "").unwrap();
        let rng = SplitMix64::new(0);
        assert_eq!(
            split.pick(&HeaderMap::new(), None, &rng),
            (&"only", Pick::Sticky)
        );
        let split = Split::new([("only", 1)], None, "").unwrap();
        assert_eq!(split.pick(&user(1), None, &rng), (&"only", Pick::Random));
    }

    #[test]
    fn invalid_splits_are_refused() {
        let none: [(&str, u32); 0] = [];
        let cases: Vec<(Result<Split<&str>, SplitError>, &str)> = vec![
            (Split::new(none, None, ""), "at least one cluster"),
            (Split::new([("a", 0), ("b", 0)], None, ""), "add up to zero"),
            (
                Split::new((0..=MAX_CLUSTERS).map(|_| ("x", 1)), None, ""),
                "more than the 256 allowed",
            ),
            (
                Split::new([("a", 1)], Some(CohortKey::Cookie("".into())), ""),
                "not a cookie name",
            ),
            (
                Split::new([("a", 1)], Some(CohortKey::Cookie("a=b".into())), ""),
                "not a cookie name",
            ),
            (
                Split::new([("a", 1)], Some(CohortKey::Cookie("a b".into())), ""),
                "not a cookie name",
            ),
        ];
        for (got, want) in cases {
            let err = got.unwrap_err().to_string();
            assert!(err.contains(want), "{err:?} does not say {want:?}");
        }
        let err = Split::new([("a", u32::MAX), ("b", 1)], None, "").unwrap_err();
        assert!(err.to_string().contains("add up to 4294967296"), "{err}");
        let max = Split::new([("a", u32::MAX - 1), ("b", 1)], None, "").unwrap();
        assert_eq!(max.total_weight(), u64::from(u32::MAX));
        assert_eq!(max.index_of_bucket(max.total_weight() - 1), 1);
        let many = Split::new((0..MAX_CLUSTERS).map(|_| ("x", 1)), None, "").unwrap();
        assert_eq!(many.index_of_bucket(255), MAX_CLUSTERS - 1);
    }

    #[test]
    fn accessors() {
        let split = split_of(&[3, 7], header_key(), "s");
        let got: Vec<_> = split.clusters().map(|(t, w)| (*t, w)).collect();
        assert_eq!(got, [("a", 3), ("b", 7)]);
        assert_eq!(split.cohort_key(), header_key().as_ref());
        assert_ne!(split.hash(b"k"), split_of(&[1], None, "").hash(b"k"));
        assert_eq!(split_of(&[1], None, "").hash(b"k"), hash_key(b"k"));
        assert!(std::error::Error::source(&SplitError("x".into())).is_none());
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(256))]

        /// Growing the last cluster's weight while shrinking the others
        /// never moves a key out of it.
        #[test]
        fn growing_the_last_cluster_is_monotone(
            before in proptest::collection::vec(0u32..1_000, 1..5),
            last in 0u32..1_000,
            grow in 0u32..1_000,
            shrink in proptest::collection::vec(0u32..1_000, 1..5),
            keys in proptest::collection::vec(any::<u64>(), 1..200),
        ) {
            let mut w1 = before.clone();
            w1.push(last);
            let mut w2: Vec<u32> = before
                .iter()
                .zip(shrink.iter().chain(std::iter::repeat(&0)))
                .map(|(&w, &s)| w.saturating_sub(s))
                .collect();
            w2.push(last + grow);
            prop_assume!(w1.iter().any(|&w| w > 0) && w2.iter().any(|&w| w > 0));
            let s1 = Split::new(w1.iter().map(|&w| ((), w)), None, "").unwrap();
            let s2 = Split::new(w2.iter().map(|&w| ((), w)), None, "").unwrap();
            let last_index = w1.len() - 1;
            for h in keys {
                if s1.index_of_bucket(s1.bucket(h)) == last_index {
                    prop_assert_eq!(s2.index_of_bucket(s2.bucket(h)), last_index);
                }
            }
        }

        /// A bucket's cluster is the one whose range holds it, found by a
        /// linear scan.
        #[test]
        fn bucket_owner_equals_linear_scan(
            weights in proptest::collection::vec(0u32..50, 1..8),
            h in any::<u64>(),
        ) {
            prop_assume!(weights.iter().any(|&w| w > 0));
            let split = Split::new(weights.iter().map(|&w| ((), w)), None, "").unwrap();
            let b = split.bucket(h);
            prop_assert!(b < split.total_weight());
            let mut start = 0u64;
            let mut want = None;
            for (i, &w) in weights.iter().enumerate() {
                if b < start + u64::from(w) {
                    want = Some(i);
                    break;
                }
                start += u64::from(w);
            }
            prop_assert_eq!(Some(split.index_of_bucket(b)), want);
        }

        /// Buckets keep the order of hashes.
        #[test]
        fn buckets_are_monotone_in_the_hash(
            total in 1u32..u32::MAX,
            a in any::<u64>(),
            b in any::<u64>(),
        ) {
            let split = Split::new([((), total)], None, "").unwrap();
            let (lo, hi) = (a.min(b), a.max(b));
            prop_assert!(split.bucket(lo) <= split.bucket(hi));
        }
    }
}
