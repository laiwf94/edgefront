//! The proxy's route table, compiled from the `routes` of a [`Config`].
//!
//! Each config route becomes a [`RequestMatch`] (its path, methods, headers
//! and query) and a [`Target`]: its position in the config, for the
//! filters attached to it, and the cluster it sends to, or the weighted
//! [`Split`] that picks one per request.
//!
//! **Order.** The routes go into a [`RouteTree`], which answers with the
//! first route that matches, in the order the routes are given. They are
//! given most specific path first: by the length of the literal text the
//! path must start with (a prefix or an exact path, or a regex's literal
//! start, see [`regex_literal_prefix`]), longest first, and at equal length
//! an exact path before a prefix before a regex; routes that tie keep their
//! config order. For steer's routes, which have only a host and a prefix
//! and never repeat one, that is exactly steer's longest-prefix rule
//! whatever order the file lists them in, and a property test below holds
//! it to [`super::Router`]. Routes that share a path, such as a canary
//! route that asks for a header ahead of the plain route for the same
//! prefix, are tried in config order.
//!
//! [`Config`]: edgefront_core::config::Config

use std::cmp::Reverse;
use std::net::IpAddr;

use edgefront_core::config::{Cohort, Route, ValueMatch, ValueTest as ConfigTest};
use http::header::{HeaderMap, HeaderName};

use super::matcher::{
    HeaderMatcher, MatchError, MethodMatcher, PathKind, PathMatcher, QueryMatcher, RequestMatch,
    RequestView, StringKind, StringMatcher, ValueTest,
};
use super::split::{CohortKey, Pick, Split};
use super::tree::{RouteTree, regex_literal_prefix};
use crate::balancer::rng::Rng;

/// Where a matched route sends its request.
#[derive(Debug, Clone)]
pub struct Target {
    /// The route's position in the config.
    pub route: usize,
    /// The cluster, by its position in the config, or the split over
    /// several.
    pub clusters: Clusters,
}

/// One cluster or a weighted split over several, by position in the
/// config.
#[derive(Debug, Clone)]
pub enum Clusters {
    One(usize),
    Split(Split<usize>),
}

impl Target {
    /// The cluster for this request and how it was chosen: always
    /// [`Pick::Sticky`] for a route with one cluster. `client` is the
    /// client's address, for a split keyed on it; `rng` draws only for a
    /// split whose request carries no cohort key, so a route with one
    /// cluster never moves the proxy's random sequence.
    pub fn pick(
        &self,
        headers: &HeaderMap,
        client: Option<IpAddr>,
        rng: &dyn Rng,
    ) -> (usize, Pick) {
        match &self.clusters {
            Clusters::One(c) => (*c, Pick::Sticky),
            Clusters::Split(split) => {
                let (&c, how) = split.pick(headers, client, rng);
                (c, how)
            }
        }
    }
}

/// The compiled routes of one config.
#[derive(Debug, Clone)]
pub struct RouteTable {
    tree: RouteTree<Target>,
}

/// A route that could not be compiled, with the config path of the
/// field at fault.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableError {
    pub path: String,
    pub message: String,
}

impl std::fmt::Display for TableError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

impl std::error::Error for TableError {}

impl RouteTable {
    /// Compiles `routes`. `cluster` gives a cluster's position from its
    /// name. Fails only for what config validation already refuses (a bad
    /// regex or header name, an unknown cluster, weights adding up to
    /// zero), so a validated config always compiles.
    pub fn new(
        routes: &[Route],
        cluster: impl Fn(&str) -> Option<usize>,
    ) -> Result<RouteTable, TableError> {
        let mut compiled = Vec::with_capacity(routes.len());
        for (i, r) in routes.iter().enumerate() {
            let at = |field: &str| {
                if field.is_empty() {
                    format!("routes[{i}]")
                } else {
                    format!("routes[{i}].{field}")
                }
            };
            let fail = |field: &str, e: MatchError| TableError {
                path: at(field),
                message: e.to_string(),
            };
            let matcher = request_match(r).map_err(|(field, e)| fail(&field, e))?;
            let clusters =
                match &r.weighted_clusters {
                    None => Clusters::One(cluster(&r.cluster).ok_or_else(|| TableError {
                        path: at("cluster"),
                        message: format!("unknown cluster {:?}", r.cluster),
                    })?),
                    Some(w) => {
                        let mut targets = Vec::with_capacity(w.clusters.len());
                        for (j, c) in w.clusters.iter().enumerate() {
                            let index = cluster(&c.name).ok_or_else(|| TableError {
                                path: at(&format!("weighted_clusters.clusters[{j}].name")),
                                message: format!("unknown cluster {:?}", c.name),
                            })?;
                            targets.push((index, c.weight));
                        }
                        let key = w.cohort.as_ref().map(cohort_key).transpose().map_err(|e| {
                            TableError {
                                path: at("weighted_clusters.cohort"),
                                message: e,
                            }
                        })?;
                        let split = Split::new(targets, key, &w.salt).map_err(|e| TableError {
                            path: at("weighted_clusters"),
                            message: e.to_string(),
                        })?;
                        Clusters::Split(split)
                    }
                };
            compiled.push((r.host.as_str(), matcher, Target { route: i, clusters }));
        }
        let order = match_order(routes);
        let mut slots: Vec<Option<_>> = compiled.into_iter().map(Some).collect();
        let tree = RouteTree::new(
            order
                .into_iter()
                .map(|i| slots[i].take().expect("each route is ordered once")),
        );
        Ok(RouteTable { tree })
    }

    /// The route for a request, whose `host` is as sent (see
    /// [`super::normalize_host`]).
    pub fn route(&self, host: &str, req: &RequestView<'_>) -> Option<&Target> {
        self.tree.route(host, req)
    }

    /// The number of routes.
    pub fn len(&self) -> usize {
        self.tree.len()
    }

    /// Whether there are no routes.
    pub fn is_empty(&self) -> bool {
        self.tree.is_empty()
    }
}

/// The order routes are tried in: most specific path first, config order
/// among equals (see the module docs).
pub fn match_order(routes: &[Route]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..routes.len()).collect();
    order.sort_by_cached_key(|&i| Reverse(specificity(&routes[i])));
    order
}

/// The length of the literal text a route's path must start with, and its
/// rank at that length: exact 2, prefix 1, regex 0.
fn specificity(r: &Route) -> (usize, u8) {
    if !r.path.is_empty() {
        (r.path.len(), 2)
    } else if !r.path_regex.is_empty() {
        (regex_literal_prefix(&r.path_regex).len(), 0)
    } else {
        (r.path_prefix.len(), 1)
    }
}

/// A route's conditions beside its host, or the field that failed and why.
pub fn request_match(r: &Route) -> Result<RequestMatch, (String, MatchError)> {
    let (kind, pattern, field) = if !r.path.is_empty() {
        (PathKind::Exact, r.path.as_str(), "path")
    } else if !r.path_regex.is_empty() {
        (PathKind::Regex, r.path_regex.as_str(), "path_regex")
    } else {
        (PathKind::Prefix, r.path_prefix.as_str(), "path_prefix")
    };
    let path = PathMatcher::new(kind, pattern, r.ignore_case).map_err(|e| (field.into(), e))?;
    let method = if r.methods.is_empty() {
        None
    } else {
        Some(MethodMatcher::new(&r.methods).map_err(|e| ("methods".into(), e))?)
    };
    let mut headers = Vec::with_capacity(r.headers.len());
    for (j, h) in r.headers.iter().enumerate() {
        let test = value_test(h).map_err(|e| (format!("headers[{j}]"), e))?;
        let m = HeaderMatcher::new(&h.name, test).map_err(|e| (format!("headers[{j}].name"), e))?;
        headers.push(m.invert(h.invert).missing_as_empty(h.missing_as_empty));
    }
    let mut query = Vec::with_capacity(r.query.len());
    for (j, q) in r.query.iter().enumerate() {
        let test = value_test(q).map_err(|e| (format!("query[{j}]"), e))?;
        query.push(
            QueryMatcher::new(&q.name, test)
                .invert(q.invert)
                .missing_as_empty(q.missing_as_empty),
        );
    }
    Ok(RequestMatch {
        path: Some(path),
        method,
        headers,
        query,
    })
}

fn value_test(m: &ValueMatch) -> Result<ValueTest, MatchError> {
    let string = |kind, pattern: &str| {
        StringMatcher::new(kind, pattern, m.ignore_case).map(ValueTest::Value)
    };
    match &m.test {
        ConfigTest::Exact(p) => string(StringKind::Exact, p),
        ConfigTest::Prefix(p) => string(StringKind::Prefix, p),
        ConfigTest::Suffix(p) => string(StringKind::Suffix, p),
        ConfigTest::Contains(p) => string(StringKind::Contains, p),
        ConfigTest::Regex(p) => string(StringKind::Regex, p),
        ConfigTest::Present => Ok(ValueTest::Present),
        ConfigTest::Absent => Ok(ValueTest::Absent),
        &ConfigTest::Range { start, end } => Ok(ValueTest::Range(start..end)),
    }
}

fn cohort_key(c: &Cohort) -> Result<CohortKey, String> {
    Ok(match c {
        Cohort::Header(h) => CohortKey::Header(
            HeaderName::from_bytes(h.as_bytes())
                .map_err(|_| format!("invalid header name {h:?}"))?,
        ),
        Cohort::Cookie(name) => CohortKey::Cookie(name.as_str().into()),
        Cohort::ClientAddress => CohortKey::ClientAddress,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::balancer::rng::SplitMix64;
    use crate::route::Router;
    use edgefront_core::config::Config;
    use http::{HeaderValue, Method};
    use proptest::prelude::*;

    fn config(routes: &str) -> Config {
        Config::from_json(
            format!(
                r#"{{"listen":"127.0.0.1:0","routes":[{routes}],
                "clusters":[{{"name":"a","endpoints":[{{"address":"127.0.0.1:1"}}]}},
                            {{"name":"b","endpoints":[{{"address":"127.0.0.1:2"}}]}},
                            {{"name":"c","endpoints":[{{"address":"127.0.0.1:3"}}]}}]}}"#
            )
            .as_bytes(),
        )
        .unwrap()
    }

    fn table(cfg: &Config) -> RouteTable {
        RouteTable::new(&cfg.routes, |name| {
            cfg.clusters.iter().position(|c| c.name == name)
        })
        .unwrap()
    }

    struct Req<'a> {
        method: Method,
        path: &'a str,
        query: Option<&'a str>,
        headers: HeaderMap,
    }

    fn req<'a>(method: &str, target: &'a str, headers: &[(&str, &str)]) -> Req<'a> {
        let (path, query) = match target.split_once('?') {
            Some((p, q)) => (p, Some(q)),
            None => (target, None),
        };
        let mut map = HeaderMap::new();
        for (k, v) in headers {
            map.append(
                HeaderName::from_bytes(k.as_bytes()).unwrap(),
                HeaderValue::from_str(v).unwrap(),
            );
        }
        Req {
            method: Method::from_bytes(method.as_bytes()).unwrap(),
            path,
            query,
            headers: map,
        }
    }

    /// The config position of the route `host` and `r` reach.
    fn route_of(t: &RouteTable, host: &str, r: &Req<'_>) -> Option<usize> {
        let view = RequestView::new(
            &r.method,
            r.path.as_bytes(),
            r.query.map(str::as_bytes),
            &r.headers,
        );
        t.route(host, &view).map(|t| t.route)
    }

    #[test]
    fn every_condition_in_the_config_is_compiled() {
        let cfg = config(
            r#"{"path":"/exact","cluster":"a"},
               {"path_regex":"/v[0-9]+/items","ignore_case":true,"cluster":"a"},
               {"path_prefix":"/api/","methods":["POST","PURGE"],"cluster":"b"},
               {"path_prefix":"/api/","headers":[{"name":"X-Canary","exact":"ON","ignore_case":true}],"cluster":"b"},
               {"path_prefix":"/api/","headers":[{"name":"x-debug","present":true}],"query":[{"name":"v","range":{"start":2,"end":4}}],"cluster":"c"},
               {"path_prefix":"/api/","query":[{"name":"beta","absent":true,"invert":true}],"cluster":"c"},
               {"path_prefix":"/api/","headers":[{"name":"x-tier","regex":"gold|silver","invert":true,"missing_as_empty":true}],"cluster":"a"},
               {"path_prefix":"/api/","cluster":"c"}"#,
        );
        let t = table(&cfg);
        assert_eq!(t.len(), 8);
        let cases: &[(Req<'_>, Option<usize>)] = &[
            (req("GET", "/exact", &[]), Some(0)),
            (req("GET", "/exact/", &[]), None),
            (req("GET", "/V12/ITEMS", &[]), Some(1)),
            (req("GET", "/v/items", &[]), None),
            (req("PURGE", "/api/x", &[]), Some(2)),
            (req("GET", "/api/x", &[("x-canary", "on")]), Some(3)),
            (req("GET", "/api/x?v=3", &[("x-debug", "")]), Some(4)),
            (req("GET", "/api/x?v=4", &[("x-debug", "1")]), Some(6)),
            (req("GET", "/api/x?beta", &[("x-tier", "gold")]), Some(5)),
            (req("GET", "/api/x", &[]), Some(6)),
            (req("GET", "/api/x", &[("x-tier", "silver")]), Some(7)),
            (req("GET", "/other", &[]), None),
        ];
        for (r, want) in cases {
            assert_eq!(
                route_of(&t, "any.example", r),
                *want,
                "{} {}",
                r.method,
                r.path
            );
        }
    }

    #[test]
    fn most_specific_path_first_then_config_order() {
        let cfg = config(
            r#"{"path_prefix":"/","headers":[{"name":"x-all","present":true}],"cluster":"a"},
               {"path_prefix":"/api/","cluster":"b"},
               {"path_regex":"/api/v[0-9]+/.*","cluster":"c"},
               {"path":"/api/v1/","cluster":"a"},
               {"path_prefix":"/api/v1/","cluster":"b"}"#,
        );
        assert_eq!(match_order(&cfg.routes), vec![3, 4, 2, 1, 0]);
        let t = table(&cfg);
        let route = |path, headers: &[(&str, &str)]| route_of(&t, "h", &req("GET", path, headers));
        assert_eq!(route("/api/v1/", &[]), Some(3));
        assert_eq!(route("/api/v1/x", &[]), Some(4));
        assert_eq!(route("/api/v2/x", &[]), Some(2));
        assert_eq!(route("/api/x", &[("x-all", "1")]), Some(1));
        assert_eq!(route("/x", &[("x-all", "1")]), Some(0));
        assert_eq!(route("/x", &[]), None);
    }

    #[test]
    fn a_split_picks_by_weight_and_keeps_cohorts() {
        let cfg = config(
            r#"{"weighted_clusters":{"clusters":[{"name":"a","weight":90},{"name":"b","weight":10}],
                "cohort":{"header":"X-User"},"salt":"rollout"}}"#,
        );
        let t = table(&cfg);
        let r = req("GET", "/", &[]);
        let view = RequestView::new(&r.method, b"/", None, &r.headers);
        let target = t.route("h", &view).unwrap();
        let rng = SplitMix64::new(7);
        let mut counts = [0usize; 3];
        for _ in 0..100_000 {
            let (c, how) = target.pick(&HeaderMap::new(), None, &rng);
            assert_eq!(how, Pick::Random);
            counts[c] += 1;
        }
        assert!((89_000..=91_000).contains(&counts[0]), "{counts:?}");
        assert_eq!(counts[0] + counts[1], 100_000);
        for user in 0..200 {
            let mut h = HeaderMap::new();
            h.insert(
                "x-user",
                HeaderValue::from_str(&format!("u{user}")).unwrap(),
            );
            let (first, how) = target.pick(&h, None, &rng);
            assert_eq!(how, Pick::Sticky);
            for _ in 0..5 {
                assert_eq!(target.pick(&h, None, &rng).0, first);
            }
        }

        let one = config(r#"{"cluster":"c"}"#);
        let t = table(&one);
        let target = t.route("h", &view).unwrap();
        let before = rng.next_u64();
        let rng = SplitMix64::new(before);
        assert_eq!(
            target.pick(&HeaderMap::new(), None, &rng),
            (2, Pick::Sticky)
        );
        // A single cluster draws nothing.
        assert_eq!(rng.next_u64(), SplitMix64::new(before).next_u64());
    }

    #[test]
    fn cohort_keys_from_config() {
        for (cohort, key) in [
            (
                r#"{"header":"X-User"}"#,
                CohortKey::Header(HeaderName::from_static("x-user")),
            ),
            (r#"{"cookie":"uid"}"#, CohortKey::Cookie("uid".into())),
            (r#"{"client_address":true}"#, CohortKey::ClientAddress),
        ] {
            let cfg = config(&format!(
                r#"{{"weighted_clusters":{{"clusters":[{{"name":"a","weight":1}}],"cohort":{cohort}}}}}"#
            ));
            let t = table(&cfg);
            let r = req("GET", "/", &[]);
            let view = RequestView::new(&r.method, b"/", None, &r.headers);
            let Clusters::Split(split) = &t.route("h", &view).unwrap().clusters else {
                panic!("a split");
            };
            assert_eq!(split.cohort_key(), Some(&key));
        }
    }

    #[test]
    fn unknown_clusters_are_refused_with_their_path() {
        let cfg = config(
            r#"{"cluster":"a"},{"path_prefix":"/w","weighted_clusters":{"clusters":[{"name":"a","weight":1},{"name":"b","weight":1}]}}"#,
        );
        let only_a = |name: &str| (name == "a").then_some(0);
        let e = RouteTable::new(&cfg.routes, only_a).unwrap_err();
        assert_eq!(e.path, "routes[1].weighted_clusters.clusters[1].name");
        let e = RouteTable::new(&cfg.routes, |_| None).unwrap_err();
        assert_eq!(e.to_string(), "routes[0].cluster: unknown cluster \"a\"");
        let mut bad = cfg.routes.clone();
        bad[0].path_regex = "(".into();
        bad[0].path_prefix.clear();
        let e = RouteTable::new(&bad, only_a).unwrap_err();
        assert_eq!(e.path, "routes[0].path_regex");
        assert!(RouteTable::new(&[], only_a).unwrap().is_empty());
    }

    fn steer_route() -> impl Strategy<Value = (String, String)> {
        (
            prop_oneof![
                Just("*"),
                Just("a.example.com"),
                Just("*.example.com"),
                Just("b.a.example.com")
            ],
            prop::collection::vec(
                prop_oneof![Just("a"), Just("b"), Just("ab"), Just("")],
                0..4,
            ),
        )
            .prop_map(|(host, segs)| {
                let mut p = String::from("/");
                for (i, s) in segs.iter().enumerate() {
                    if s.is_empty() {
                        if i == segs.len() - 1 && p.len() > 1 {
                            p.push('/');
                        }
                        continue;
                    }
                    if !p.ends_with('/') {
                        p.push('/');
                    }
                    p.push_str(s);
                }
                (host.to_owned(), p)
            })
    }

    proptest! {
        /// steer's routes, in any order, reach the route steer's
        /// longest-prefix router picks.
        #[test]
        fn steer_routes_route_as_steer_did(
            routes in prop::collection::vec(steer_route(), 1..24),
            hosts in prop::collection::vec(
                prop_oneof![Just("a.example.com"), Just("x.example.com"), Just("b.a.example.com"), Just("other.org"), Just("A.Example.com:8080")],
                1..6,
            ),
            paths in prop::collection::vec(
                prop_oneof![Just("/"), Just("/a"), Just("/a/"), Just("/a/b"), Just("/ab"), Just("/b/ab/a"), Just("/abc")],
                1..8,
            ),
        ) {
            let mut seen = std::collections::HashSet::new();
            let routes: Vec<Route> = routes
                .into_iter()
                .filter(|r| seen.insert(r.clone()))
                .map(|(host, path_prefix)| Route {
                    host,
                    path_prefix,
                    cluster: "a".into(),
                    ..Route::default()
                })
                .collect();
            let table = RouteTable::new(&routes, |_| Some(0)).unwrap();
            let router = Router::new(
                routes.iter().enumerate().map(|(i, r)| (r.host.as_str(), r.path_prefix.as_str(), i)),
            );
            let headers = HeaderMap::new();
            for host in &hosts {
                for path in &paths {
                    let view = RequestView::new(&Method::GET, path.as_bytes(), None, &headers);
                    let ours = table.route(host, &view).map(|t| t.route);
                    prop_assert_eq!(ours, router.route(host, path.as_bytes()).copied(), "{} {}", host, path);
                }
            }
        }
    }
}
