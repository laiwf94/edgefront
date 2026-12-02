//! Maps a request's host and path to a route, ported from steer's
//! `internal/route`.
//!
//! Matching follows Envoy's virtual hosts: the host picks one virtual host
//! first (an exact name beats the longest `*.suffix` wildcard, which beats
//! `*`), then the longest path prefix inside that virtual host wins. There is
//! no fall-through to a less specific virtual host, so adding a route for one
//! host can never change where another host's requests go.
//!
//! The decisions are steer's, byte for byte; only the data structures
//! differ. steer scanned wildcard hosts and each virtual host's prefixes in
//! turn. Here exact and wildcard hosts are hash lookups (one per label of the
//! request host) and prefixes live in a radix trie, so a lookup does not slow
//! down as routes are added.
//!
//! [`tree::RouteTree`] is the table for routes with the full set of
//! [`matcher`] conditions (path exact, prefix or regex, method, headers and
//! query): the same host choice, then the first route in config order whose
//! conditions all hold, found through a path index instead of a scan.
//! [`split::Split`] then shares a route's traffic between clusters by
//! weight, with sticky canary cohorts keyed on a header, a cookie or the
//! client address. [`table::RouteTable`] compiles a config's routes into
//! a tree and its splits, most specific path first, which is the table the
//! proxy serves. [`policy::RoutePolicy`] lays a route's own timeout,
//! retry, header and host settings over its cluster's defaults.

mod dfa;
mod host;
pub mod matcher;
pub mod policy;
mod prefix;
pub mod split;
pub mod table;
pub mod tree;

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

pub use host::normalize_host;
use prefix::PrefixTree;

/// A fast hash for host names: eight bytes per round of rotate, xor and
/// multiply, then a final mix (MurmurHash3's) so every input bit reaches
/// the low bits the table indexes with. The std default, SipHash, costs
/// several times more on a 20 to 30 byte host. Flooding is not a concern:
/// the maps are built from config and only read per request, so a crafted
/// host can at worst probe one group of slots.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct HostHasher(u64);

impl Hasher for HostHasher {
    fn write(&mut self, bytes: &[u8]) {
        const K: u64 = 0x517c_c1b7_2722_0a95;
        let (chunks, tail) = bytes.as_chunks::<8>();
        for chunk in chunks {
            let word = u64::from_le_bytes(*chunk);
            self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(K);
        }
        if !tail.is_empty() {
            let mut last = [0u8; 8];
            last[..tail.len()].copy_from_slice(tail);
            let word = u64::from_le_bytes(last) ^ ((tail.len() as u64) << 59);
            self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(K);
        }
    }

    fn finish(&self) -> u64 {
        let mut h = self.0;
        h ^= h >> 33;
        h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
        h ^= h >> 33;
        h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
        h ^ (h >> 33)
    }
}

type HostMap = HashMap<Box<str>, usize, BuildHasherDefault<HostHasher>>;

/// Picks a virtual host for a normalised request host: an exact name, else
/// the longest `*.suffix` wildcard, else `*`. Shared by [`Router`] and
/// [`tree::RouteTree`], so both choose hosts the same way.
#[derive(Debug, Clone)]
pub(crate) struct HostIndex {
    /// Virtual hosts by exact host name.
    exact: HostMap,
    /// Wildcard virtual hosts by suffix, dot included: `*.example.com` is
    /// stored under `.example.com`.
    suffixes: HostMap,
    /// The shortest and longest key in `suffixes`, so a lookup only probes
    /// host suffixes that could be there.
    suffix_lens: (usize, usize),
    /// The `*` virtual host.
    any: Option<usize>,
    /// The number of virtual hosts.
    count: usize,
}

impl Default for HostIndex {
    fn default() -> Self {
        Self {
            exact: HostMap::default(),
            suffixes: HostMap::default(),
            suffix_lens: (usize::MAX, 0),
            any: None,
            count: 0,
        }
    }
}

impl HostIndex {
    /// The virtual host for `pattern` (`*`, `*.suffix` or an exact name),
    /// and whether it is new. Virtual hosts are numbered from 0 in the
    /// order their patterns first appear.
    pub(crate) fn insert(&mut self, pattern: &str) -> (usize, bool) {
        let next = self.count;
        let slot = if pattern == "*" {
            self.any.get_or_insert(next)
        } else if let Some(suffix) = pattern.strip_prefix('*').filter(|s| s.starts_with('.')) {
            let (min, max) = &mut self.suffix_lens;
            (*min, *max) = ((*min).min(suffix.len()), (*max).max(suffix.len()));
            self.suffixes.entry(suffix.into()).or_insert(next)
        } else {
            self.exact.entry(pattern.into()).or_insert(next)
        };
        let vhost = *slot;
        if vhost == next {
            self.count += 1;
        }
        (vhost, vhost == next)
    }

    /// The virtual host for a host already passed through
    /// [`normalize_host`].
    pub(crate) fn get(&self, host: &str) -> Option<usize> {
        if let Some(&v) = self.exact.get(host) {
            return Some(v);
        }
        // A suffix matches when the host ends with it and has at least one
        // byte before it, so every candidate starts at a dot past the first
        // byte. Leftmost dot first means longest suffix first.
        let (min, max) = self.suffix_lens;
        for (at, _) in host.match_indices('.').filter(|&(at, _)| at > 0) {
            let len = host.len() - at;
            if len < min {
                break;
            }
            if len > max {
                continue;
            }
            if let Some(&v) = self.suffixes.get(&host[at..]) {
                return Some(v);
            }
        }
        self.any
    }
}

/// An immutable routing table, safe to share between threads.
///
/// `T` is whatever a route resolves to: a cluster name, an index into the
/// config, or a whole route.
#[derive(Debug, Clone)]
pub struct Router<T> {
    hosts: HostIndex,
    vhosts: Vec<PrefixTree<usize>>,
    routes: Vec<T>,
}

impl<T> Router<T> {
    /// Builds a router from `(host pattern, path prefix, target)` triples.
    ///
    /// A host pattern is `*`, `*.suffix` or an exact name, compared with the
    /// normalised request host as given, so patterns should already be
    /// lower case (config validation does that). Of two routes with the same
    /// host and prefix, the first wins.
    pub fn new<I, H, P>(routes: I) -> Self
    where
        I: IntoIterator<Item = (H, P, T)>,
        H: AsRef<str>,
        P: AsRef<str>,
    {
        let mut router = Self {
            hosts: HostIndex::default(),
            vhosts: Vec::new(),
            routes: Vec::new(),
        };
        for (host, prefix, target) in routes {
            let (vhost, new) = router.hosts.insert(host.as_ref());
            if new {
                router.vhosts.push(PrefixTree::default());
            }
            router.vhosts[vhost].insert(prefix.as_ref().as_bytes(), router.routes.len());
            router.routes.push(target);
        }
        router
    }

    /// The route for a request. `host` is the Host header as sent (case,
    /// port, brackets and a trailing dot are ignored, see
    /// [`normalize_host`]); `path` should already be cleaned (see
    /// [`crate::path::RequestTarget::clean_path`]), since a prefix is
    /// matched byte for byte. A path may be any bytes, as a decoded `%ff`
    /// is.
    pub fn route(&self, host: &str, path: impl AsRef<[u8]>) -> Option<&T> {
        self.route_normalized(&normalize_host(host), path)
    }

    /// As [`Router::route`], for a host already passed through
    /// [`normalize_host`].
    pub fn route_normalized(&self, host: &str, path: impl AsRef<[u8]>) -> Option<&T> {
        let vhost = self.hosts.get(host)?;
        let index = *self.vhosts[vhost].longest_prefix(path.as_ref())?;
        Some(&self.routes[index])
    }

    /// The number of routes, duplicates included.
    pub fn len(&self) -> usize {
        self.routes.len()
    }

    /// Whether the router has no routes, and so matches nothing.
    pub fn is_empty(&self) -> bool {
        self.routes.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn host_hash(bytes: &[u8]) -> u64 {
        let mut h = HostHasher::default();
        h.write(bytes);
        h.finish()
    }

    /// Hosts that differ in one byte anywhere spread over the low bits a
    /// table indexes with, and trailing zero bytes still count.
    #[test]
    fn host_hash_spreads_similar_names() {
        for bits in [6u32, 10] {
            let mask = (1u64 << bits) - 1;
            let mut seen = HashSet::new();
            for n in 0..(4u64 << bits) {
                seen.insert(host_hash(format!("svc{n}.example.com").as_bytes()) & mask);
            }
            // Four keys per slot leave about 2% of slots empty.
            assert!(
                seen.len() as u64 * 100 >= (mask + 1) * 95,
                "{bits}: {}",
                seen.len()
            );
        }
        assert_ne!(host_hash(b"abcdefgh"), host_hash(b"abcdefgh\0"));
        assert_ne!(host_hash(b"a"), host_hash(b"a\0"));
        assert_ne!(host_hash(b""), host_hash(b"\0"));
        assert_eq!(
            host_hash(b"shop.example.com"),
            host_hash(b"shop.example.com")
        );
    }

    /// steer's TestMatch, case for case.
    #[test]
    fn steer_match_vectors() {
        let r = Router::new([
            ("*", "/", "default"),
            ("*", "/api/", "api"),
            ("*", "/api/v2/", "api-v2"),
            ("shop.example.com", "/", "shop"),
            ("*.example.com", "/", "wild"),
            ("*.eu.example.com", "/static/", "eu-static"),
        ]);
        let cases = [
            ("other.org", "/", Some("default")),
            ("other.org", "/api/users", Some("api")),
            ("other.org", "/api/v2/users", Some("api-v2")),
            ("other.org", "/api", Some("default")),
            ("SHOP.example.com:8443", "/api/x", Some("shop")),
            ("shop.example.com.", "/", Some("shop")),
            ("a.example.com", "/api/x", Some("wild")),
            ("a.b.example.com", "/", Some("wild")),
            ("example.com", "/", Some("default")),
            ("x.eu.example.com", "/static/a.css", Some("eu-static")),
            ("x.eu.example.com", "/index.html", None), // no fall-through
            ("[::1]:8080", "/api/", Some("api")),
            ("[::1]", "/", Some("default")),
        ];
        for (host, path, want) in cases {
            assert_eq!(
                r.route(host, path).copied(),
                want,
                "route({host:?}, {path:?})"
            );
        }
        let only_a = Router::new([("a.com", "/", "a")]);
        assert_eq!(
            only_a.route("b.com", "/"),
            None,
            "matched without a catch-all host"
        );
        assert_eq!(only_a.route("A.com", "/x"), Some(&"a"));
    }

    #[test]
    fn wildcard_needs_a_label_before_the_suffix() {
        let r = Router::new([("*.example.com", "/", 1), ("*", "/", 0)]);
        assert_eq!(r.route(".example.com", "/"), Some(&0));
        assert_eq!(r.route("example.com", "/"), Some(&0));
        assert_eq!(r.route("x.example.com", "/"), Some(&1));
        assert_eq!(r.route("..example.com", "/"), Some(&1));
    }

    #[test]
    fn longest_wildcard_suffix_wins() {
        let r = Router::new([
            ("*.com", "/", 1),
            ("*.b.com", "/", 2),
            ("*.a.b.com", "/", 3),
        ]);
        assert_eq!(r.route("x.com", "/"), Some(&1));
        assert_eq!(r.route("x.b.com", "/"), Some(&2));
        assert_eq!(r.route("a.b.com", "/"), Some(&2));
        assert_eq!(r.route("x.a.b.com", "/"), Some(&3));
        assert_eq!(r.route("com", "/"), None);
    }

    #[test]
    fn patterns_that_only_look_like_wildcards_are_exact() {
        let r = Router::new([("*x.com", "/", 1), ("**", "/", 2), ("*", "/", 3)]);
        assert_eq!(r.route("*x.com", "/"), Some(&1));
        assert_eq!(r.route("ax.com", "/"), Some(&3));
        assert_eq!(r.route("**", "/"), Some(&2));
    }

    #[test]
    fn first_of_duplicate_routes_wins() {
        let r = Router::new([
            ("a.com", "/x", 1),
            ("a.com", "/x", 2),
            ("*", "/", 3),
            ("*", "/", 4),
        ]);
        assert_eq!(r.route("a.com", "/x/y"), Some(&1));
        assert_eq!(r.route("b.com", "/x"), Some(&3));
        assert_eq!(r.len(), 4);
    }

    #[test]
    fn empty_router_matches_nothing() {
        let r: Router<u8> = Router::new(Vec::<(&str, &str, u8)>::new());
        assert!(r.is_empty());
        assert_eq!(r.len(), 0);
        assert_eq!(r.route("a.com", "/"), None);
    }

    #[test]
    fn route_normalized_skips_normalisation() {
        let r = Router::new([("a.com", "/", 1)]);
        assert_eq!(r.route_normalized("a.com", "/"), Some(&1));
        assert_eq!(r.route_normalized("A.com", "/"), None);
        assert_eq!(r.route("A.com:1", "/"), Some(&1));
    }
}
