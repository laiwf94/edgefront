//! steer's validation rules, applied to the raw schema: defaults, ranges,
//! address and name syntax, and cross references. Every problem is
//! collected (up to [`limits::MAX_ERRORS`]) rather than stopping at the
//! first.

use std::collections::HashSet;
use std::time::Duration;

use super::raw::{
    self, RawCluster, RawConfig, RawHeaderEdits, RawHostRewrite, RawHttp2, RawMirror, RawRoute,
    RawRouteRetry, RawTls, RawValueMatch, RawWeightedClusters,
};
use super::{
    Acme, AcmeChallenge, Budget, Certificate, CipherSuite, ClientAuth, Cluster, Cohort, Config,
    ConfigError, DeltaSource, Discovery, DiscoverySource, Endpoint, FieldError, HeaderAction,
    HeaderAdd, HeaderEdits, HealthCheck, HostRewrite, Http2, IpPrefix, KubernetesSource, Mirror,
    MirrorBatch, Ocsp, OutlierDetection, Policy, Retry, RetryOverride, Route, Tls, TlsVersion,
    UpstreamProtocol, UpstreamTls, ValueMatch, ValueTest, WeightedCluster, WeightedClusters,
    defaults, go, limits,
};

const MS: i64 = 1_000_000;
const SECOND: i64 = 1_000 * MS;
const MINUTE: i64 = 60 * SECOND;
const HOUR: i64 = 60 * MINUTE;

/// The secure suites Go's `crypto/tls` offers, in its order, and whether
/// each one is TLS 1.3 only.
const SECURE_SUITES: &[(CipherSuite, bool)] = &[
    (suite(0x1301, "TLS_AES_128_GCM_SHA256"), true),
    (suite(0x1302, "TLS_AES_256_GCM_SHA384"), true),
    (suite(0x1303, "TLS_CHACHA20_POLY1305_SHA256"), true),
    (suite(0xc009, "TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA"), false),
    (suite(0xc00a, "TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA"), false),
    (suite(0xc013, "TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA"), false),
    (suite(0xc014, "TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA"), false),
    (
        suite(0xc02b, "TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256"),
        false,
    ),
    (
        suite(0xc02c, "TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384"),
        false,
    ),
    (
        suite(0xc02f, "TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256"),
        false,
    ),
    (
        suite(0xc030, "TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384"),
        false,
    ),
    (
        suite(0xcca8, "TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256"),
        false,
    ),
    (
        suite(0xcca9, "TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256"),
        false,
    ),
];

const fn suite(id: u16, name: &'static str) -> CipherSuite {
    CipherSuite { id, name }
}

/// The `modern` policy: ECDHE with AES-GCM or ChaCha20-Poly1305 only.
const MODERN: &[u16] = &[0xc02b, 0xc02f, 0xc02c, 0xc030, 0xcca9, 0xcca8];
/// The `compatible` policy: modern plus ECDHE with AES-CBC.
const COMPATIBLE: &[u16] = &[
    0xc02b, 0xc02f, 0xc02c, 0xc030, 0xcca9, 0xcca8, 0xc009, 0xc013, 0xc00a, 0xc014,
];

fn suite_by_id(id: u16) -> CipherSuite {
    SECURE_SUITES
        .iter()
        .find(|(s, _)| s.id == id)
        .map(|&(s, _)| s)
        .expect("policies only name secure suites")
}

pub(crate) fn validate(raw: &RawConfig) -> Result<Config, ConfigError> {
    let mut v = Validator::default();
    let cfg = v.config(raw);
    if v.errors.is_empty() {
        Ok(cfg)
    } else {
        Err(ConfigError::Invalid {
            errors: v.errors,
            more: v.dropped,
        })
    }
}

#[derive(Default)]
struct Validator {
    errors: Vec<FieldError>,
    dropped: usize,
}

/// Converts a value already checked to be in range; out-of-range values
/// only occur alongside a recorded error, when the config is discarded.
fn narrow<T: TryFrom<i64> + Default>(v: i64) -> T {
    T::try_from(v).unwrap_or_default()
}

fn to_std(nanos: i64) -> Duration {
    Duration::from_nanos(u64::try_from(nanos).unwrap_or(0))
}

impl Validator {
    fn add(&mut self, path: impl Into<String>, message: impl Into<String>) {
        if self.errors.len() >= limits::MAX_ERRORS {
            self.dropped += 1;
            return;
        }
        self.errors.push(FieldError {
            path: path.into(),
            message: message.into(),
        });
    }

    fn int_in(&mut self, path: &str, v: Option<i64>, def: i64, lo: i64, hi: i64) -> i64 {
        let Some(v) = v else { return def };
        if v < lo || v > hi {
            self.add(path, format!("must be between {lo} and {hi}"));
        }
        v
    }

    fn dur_in(&mut self, path: &str, v: Option<raw::Duration>, def: i64, lo: i64, hi: i64) -> i64 {
        let Some(raw::Duration(v)) = v else {
            return def;
        };
        if v < lo || v > hi {
            self.add(
                path,
                format!(
                    "must be between {} and {}",
                    go::format_duration(lo),
                    go::format_duration(hi)
                ),
            );
        }
        v
    }

    fn config(&mut self, raw: &RawConfig) -> Config {
        let mut cfg = Config {
            listen: raw.listen.clone(),
            admin_listen: raw.admin_listen.clone(),
            trusted_proxies: Vec::new(),
            tls: None,
            http2: None,
            routes: Vec::new(),
            clusters: Vec::new(),
        };
        if cfg.listen.is_empty() {
            self.add("listen", "is required, e.g. \":8080\"");
        } else if let Err(e) = check_listen(&cfg.listen) {
            self.add("listen", e);
        }
        if cfg.admin_listen.is_empty() {
            cfg.admin_listen = defaults::ADMIN_LISTEN.to_owned();
        } else if let Err(e) = check_listen(&cfg.admin_listen) {
            self.add("admin_listen", e);
        }
        if !cfg.listen.is_empty() && cfg.listen == cfg.admin_listen && !cfg.listen.ends_with(":0") {
            self.add("admin_listen", "must differ from listen");
        }

        let proxies = raw.trusted_proxies.as_deref().unwrap_or_default();
        if proxies.len() > limits::MAX_TRUSTED_PROXIES {
            self.add(
                "trusted_proxies",
                format!("at most {} entries", limits::MAX_TRUSTED_PROXIES),
            );
        }
        for (i, s) in proxies.iter().enumerate() {
            match parse_trusted_prefix(s) {
                Ok(p) => cfg.trusted_proxies.push(p),
                Err(e) => self.add(format!("trusted_proxies[{i}]"), e),
            }
        }
        if let Some(t) = &raw.tls {
            cfg.tls = Some(self.tls("tls", t));
        }
        if let Some(h) = &raw.http2 {
            cfg.http2 = Some(self.http2("http2", h));
        }

        let clusters = raw.clusters.as_deref().unwrap_or_default();
        if clusters.is_empty() {
            self.add("clusters", "at least one cluster is required");
        }
        if clusters.len() > limits::MAX_CLUSTERS {
            self.add(
                "clusters",
                format!("at most {} clusters", limits::MAX_CLUSTERS),
            );
        }
        let mut names = HashSet::new();
        for (i, rc) in clusters.iter().enumerate() {
            let path = format!("clusters[{i}]");
            let c = self.cluster(&path, rc);
            if !names.insert(c.name.clone()) {
                self.add(
                    format!("{path}.name"),
                    format!("duplicate cluster {}", go::quote(&c.name)),
                );
            }
            cfg.clusters.push(c);
        }

        let client_auth = cfg.tls.as_ref().is_some_and(|t| t.client_auth.is_some());
        for (i, c) in cfg.clusters.iter().enumerate() {
            if c.allowed_clients.is_some() && !client_auth {
                self.add(
                    format!("clusters[{i}].allowed_clients"),
                    "needs tls.client_auth, so clients present certificates",
                );
            }
        }

        let routes = raw.routes.as_deref().unwrap_or_default();
        if routes.is_empty() {
            self.add("routes", "at least one route is required");
        }
        if routes.len() > limits::MAX_ROUTES {
            self.add("routes", format!("at most {} routes", limits::MAX_ROUTES));
        }
        let mut seen = HashSet::new();
        let mut seen_conditions: Vec<(usize, ConditionKey)> = Vec::new();
        for (i, rr) in routes.iter().enumerate() {
            let path = format!("routes[{i}]");
            let r = self.route(&path, rr, &names);
            self.policy_fits(&path, &r, &cfg.clusters);
            if r.has_conditions() {
                let key = ConditionKey::of(&r);
                if let Some((j, _)) = seen_conditions.iter().find(|(_, k)| *k == key) {
                    self.add(
                        path,
                        format!(
                            "routes[{j}] has the same host and conditions, so this route never matches"
                        ),
                    );
                } else {
                    seen_conditions.push((i, key));
                }
            } else if !seen.insert((r.host.clone(), r.path_prefix.clone())) {
                self.add(
                    path,
                    format!(
                        "duplicate route for host {} and path_prefix {}",
                        go::quote(&r.host),
                        go::quote(&r.path_prefix)
                    ),
                );
            }
            cfg.routes.push(r);
        }
        cfg
    }

    fn route(&mut self, path: &str, rr: &RawRoute, clusters: &HashSet<String>) -> Route {
        let mut r = Route {
            host: go::to_lower(&rr.host),
            path_prefix: rr.path_prefix.clone(),
            path: rr.path.clone(),
            path_regex: rr.path_regex.clone(),
            ignore_case: rr.ignore_case,
            cluster: rr.cluster.clone(),
            ..Route::default()
        };
        if r.host.is_empty() {
            r.host = "*".to_owned();
        }
        if let Err(e) = check_host_pattern(&r.host) {
            self.add(format!("{path}.host"), e);
        }
        let paths = [&r.path_prefix, &r.path, &r.path_regex]
            .iter()
            .filter(|p| !p.is_empty())
            .count();
        if paths > 1 {
            self.add(path, "set at most one of path_prefix, path and path_regex");
        }
        if paths == 0 {
            r.path_prefix = "/".to_owned();
        }
        if !r.path_prefix.is_empty()
            && let Err(e) = check_path_prefix(&r.path_prefix)
        {
            self.add(format!("{path}.path_prefix"), e);
        }
        if !r.path.is_empty()
            && let Err(e) = check_path_prefix(&r.path)
        {
            self.add(format!("{path}.path"), e);
        }
        if !r.path_regex.is_empty()
            && let Err(e) = check_regex(&r.path_regex, r.ignore_case)
        {
            self.add(format!("{path}.path_regex"), e);
        }

        let methods = rr.methods.as_deref().unwrap_or_default();
        if methods.len() > limits::MAX_ROUTE_CONDITIONS {
            self.add(
                format!("{path}.methods"),
                format!("at most {} methods", limits::MAX_ROUTE_CONDITIONS),
            );
        }
        for (j, m) in methods.iter().enumerate() {
            if http::Method::from_bytes(m.as_bytes()).is_err() || m.len() > 64 {
                self.add(
                    format!("{path}.methods[{j}]"),
                    format!("{} is not a method name", go::quote(m)),
                );
            } else if !r.methods.contains(m) {
                r.methods.push(m.clone());
            }
        }
        r.headers = self.value_matches(&format!("{path}.headers"), rr.headers.as_deref(), true);
        r.query = self.value_matches(&format!("{path}.query"), rr.query.as_deref(), false);

        match (&rr.weighted_clusters, r.cluster.is_empty()) {
            (Some(_), false) => {
                self.add(path, "set cluster or weighted_clusters, not both");
            }
            (Some(w), true) => {
                r.weighted_clusters =
                    Some(self.weighted(&format!("{path}.weighted_clusters"), w, clusters));
            }
            (None, _) => {
                if !clusters.contains(&r.cluster) {
                    self.add(
                        format!("{path}.cluster"),
                        format!("unknown cluster {}", go::quote(&r.cluster)),
                    );
                }
            }
        }
        if let Some(m) = &rr.mirror {
            r.mirror = Some(self.mirror(&format!("{path}.mirror"), m, clusters));
        }
        if rr.timeout.is_some() {
            let t = self.dur_in(
                &format!("{path}.timeout"),
                rr.timeout,
                0,
                0,
                nanos(limits::MAX_ROUTE_TIMEOUT),
            );
            r.timeout = Some(to_std(t));
        }
        if let Some(o) = &rr.retry {
            r.retry = Some(self.retry_override(&format!("{path}.retry"), o));
        }
        if let Some(e) = &rr.request_headers {
            r.request_headers = self.header_edits(&format!("{path}.request_headers"), e);
        }
        if let Some(e) = &rr.response_headers {
            r.response_headers = self.header_edits(&format!("{path}.response_headers"), e);
        }
        if let Some(h) = &rr.host_rewrite {
            r.host_rewrite = self.host_rewrite(&format!("{path}.host_rewrite"), h);
        }
        r
    }

    /// A route's `retry`: each field it sets, in the range a cluster's
    /// `retry` allows. There is no `budget`: a route's retries draw on
    /// its cluster's.
    fn retry_override(&mut self, path: &str, o: &RawRouteRetry) -> RetryOverride {
        let mut out = RetryOverride::default();
        if o.max_retries.is_some() {
            let n = self.int_in(
                &format!("{path}.max_retries"),
                o.max_retries,
                0,
                0,
                limits::MAX_RETRIES.into(),
            );
            out.max_retries = Some(narrow(n));
        }
        if let Some(statuses) = &o.retry_on {
            let mut seen = HashSet::new();
            let mut list = Vec::with_capacity(statuses.len());
            for (i, &s) in statuses.iter().enumerate() {
                if !(500..=599).contains(&s) {
                    self.add(format!("{path}.retry_on[{i}]"), "must be a 5xx status");
                }
                if !seen.insert(s) {
                    self.add(
                        format!("{path}.retry_on[{i}]"),
                        format!("duplicate status {s}"),
                    );
                }
                list.push(narrow(s));
            }
            out.retry_on = Some(list);
        }
        if o.per_try_timeout.is_some() {
            let d = self.dur_in(
                &format!("{path}.per_try_timeout"),
                o.per_try_timeout,
                0,
                0,
                nanos(limits::MAX_PER_TRY_TIMEOUT),
            );
            out.per_try_timeout = Some(to_std(d));
        }
        let (lo, hi) = (nanos(limits::MIN_BACKOFF), nanos(limits::MAX_BACKOFF));
        if o.backoff_base.is_some() {
            let d = self.dur_in(&format!("{path}.backoff_base"), o.backoff_base, 0, lo, hi);
            out.backoff_base = Some(to_std(d));
        }
        if o.backoff_max.is_some() {
            let d = self.dur_in(&format!("{path}.backoff_max"), o.backoff_max, 0, lo, hi);
            out.backoff_max = Some(to_std(d));
        }
        if let Some(b) = o.max_body_bytes {
            if b < 0 || b > limits::MAX_RETRY_BODY_BYTES as i64 {
                self.add(
                    format!("{path}.max_body_bytes"),
                    format!("must be between 0 and {}", limits::MAX_RETRY_BODY_BYTES),
                );
            }
            out.max_body_bytes = Some(u64::try_from(b).unwrap_or(0));
        }
        out
    }

    /// A route's `request_headers` or `response_headers`: valid names
    /// outside [`limits::PROTECTED_HEADERS`], valid values and known
    /// actions, at most [`limits::MAX_HEADER_EDITS`] in all.
    fn header_edits(&mut self, path: &str, e: &RawHeaderEdits) -> HeaderEdits {
        let remove = e.remove.as_deref().unwrap_or_default();
        let add = e.add.as_deref().unwrap_or_default();
        if remove.len() + add.len() > limits::MAX_HEADER_EDITS {
            self.add(path, format!("at most {} edits", limits::MAX_HEADER_EDITS));
        }
        let mut out = HeaderEdits::default();
        for (i, name) in remove.iter().enumerate() {
            if let Some(n) = self.edited_name(&format!("{path}.remove[{i}]"), name) {
                out.remove.push(n);
            }
        }
        for (i, a) in add.iter().enumerate() {
            let at = format!("{path}.add[{i}]");
            let name = self.edited_name(&format!("{at}.name"), &a.name);
            if a.value.len() > limits::MAX_HEADER_VALUE_LEN {
                self.add(
                    format!("{at}.value"),
                    format!("longer than {} bytes", limits::MAX_HEADER_VALUE_LEN),
                );
            } else if http::HeaderValue::from_str(&a.value).is_err() {
                self.add(format!("{at}.value"), "is not a valid header value");
            }
            let action = if a.action.is_empty() {
                HeaderAction::Append
            } else if let Some(act) = HeaderAction::from_name(&a.action) {
                act
            } else {
                self.add(
                    format!("{at}.action"),
                    format!(
                        "unknown action {}; want append, overwrite, add_if_absent or overwrite_if_present",
                        go::quote(&a.action)
                    ),
                );
                HeaderAction::Append
            };
            if let Some(name) = name {
                out.add.push(HeaderAdd {
                    name,
                    value: a.value.clone(),
                    action,
                });
            }
        }
        out
    }

    /// A header name a route edits, lower-cased, or `None` after adding
    /// the error.
    fn edited_name(&mut self, path: &str, name: &str) -> Option<String> {
        if name.is_empty() {
            self.add(path, "is required");
            return None;
        }
        let Ok(n) = http::HeaderName::from_bytes(name.as_bytes()) else {
            self.add(path, format!("{} is not a header name", go::quote(name)));
            return None;
        };
        if limits::PROTECTED_HEADERS.contains(&n.as_str()) {
            self.add(path, format!("{n} cannot be edited by a route"));
            return None;
        }
        Some(n.as_str().to_owned())
    }

    /// A route's `host_rewrite`: exactly one of `literal` (an authority),
    /// `header` (a name a route may read) and `endpoint`.
    fn host_rewrite(&mut self, path: &str, h: &RawHostRewrite) -> Option<HostRewrite> {
        let set = [!h.literal.is_empty(), !h.header.is_empty(), h.endpoint]
            .iter()
            .filter(|s| **s)
            .count();
        if set != 1 {
            self.add(path, "set exactly one of literal, header and endpoint");
            return None;
        }
        if !h.literal.is_empty() {
            let ok = !h.literal.contains('@')
                && h.literal.parse::<http::uri::Authority>().is_ok()
                && http::HeaderValue::from_str(&h.literal).is_ok();
            if !ok {
                self.add(
                    format!("{path}.literal"),
                    format!("{} is not a host or host:port", go::quote(&h.literal)),
                );
                return None;
            }
            return Some(HostRewrite::Literal(h.literal.clone()));
        }
        if !h.header.is_empty() {
            let at = format!("{path}.header");
            let Ok(n) = http::HeaderName::from_bytes(h.header.as_bytes()) else {
                self.add(at, format!("{} is not a header name", go::quote(&h.header)));
                return None;
            };
            if limits::PROTECTED_HEADERS.contains(&n.as_str()) {
                self.add(at, format!("{n} cannot name the new host"));
                return None;
            }
            return Some(HostRewrite::Header(n.as_str().to_owned()));
        }
        Some(HostRewrite::Endpoint)
    }

    /// Whether a route's timeout and retries, laid over each cluster it
    /// sends to, give settings a cluster could have been given itself:
    /// a backoff cap no less than its base, and a per-try timeout no
    /// longer than the whole exchange's.
    fn policy_fits(&mut self, path: &str, r: &Route, clusters: &[Cluster]) {
        if r.timeout.is_none() && r.retry.is_none() {
            return;
        }
        for (name, _) in r.targets() {
            let Some(c) = clusters.iter().find(|c| c.name == name) else {
                continue;
            };
            let timeout = r.timeout.unwrap_or(c.timeout);
            let retry = match &r.retry {
                None => c.retry.clone(),
                Some(o) => {
                    // The backoff pair must hold even when the route turns
                    // retries off, so turning them back on is safe.
                    let m = o.laid_over(c.retry.as_ref());
                    if o.backoff_max.is_some() && m.backoff_max < m.backoff_base {
                        self.add(
                            format!("{path}.retry.backoff_max"),
                            format!(
                                "must not be less than backoff_base ({} on cluster {})",
                                go::format_duration(nanos(m.backoff_base)),
                                go::quote(name)
                            ),
                        );
                    }
                    o.over(c.retry.as_ref())
                }
            };
            if let Some(rt) = &retry
                && !timeout.is_zero()
                && rt.per_try_timeout > timeout
            {
                let own = r
                    .retry
                    .as_ref()
                    .is_some_and(|o| o.per_try_timeout.is_some());
                let (field, message) = if own {
                    (
                        "retry.per_try_timeout",
                        format!(
                            "must not exceed the timeout ({} on cluster {})",
                            go::format_duration(nanos(timeout)),
                            go::quote(name)
                        ),
                    )
                } else {
                    (
                        "timeout",
                        format!(
                            "must not be less than cluster {}'s retry.per_try_timeout ({})",
                            go::quote(name),
                            go::format_duration(nanos(rt.per_try_timeout))
                        ),
                    )
                };
                self.add(format!("{path}.{field}"), message);
            }
        }
    }

    /// A route's `mirror`: a known shadow cluster and the copy's limits.
    fn mirror(&mut self, path: &str, rm: &RawMirror, clusters: &HashSet<String>) -> Mirror {
        if rm.cluster.is_empty() {
            self.add(format!("{path}.cluster"), "is required");
        } else if !clusters.contains(&rm.cluster) {
            self.add(
                format!("{path}.cluster"),
                format!("unknown cluster {}", go::quote(&rm.cluster)),
            );
        }
        let sample = self.int_in(
            &format!("{path}.sample_per_million"),
            rm.sample_per_million,
            defaults::MIRROR_SAMPLE_PER_MILLION.into(),
            0,
            limits::MAX_SPLIT_WEIGHT.into(),
        );
        let body = self.int_in(
            &format!("{path}.max_body_bytes"),
            rm.max_body_bytes,
            defaults::MIRROR_BODY_BYTES as i64,
            0,
            limits::MAX_MIRROR_BODY_BYTES as i64,
        );
        let timeout = self.dur_in(
            &format!("{path}.timeout"),
            rm.timeout,
            nanos(defaults::MIRROR_TIMEOUT),
            MS,
            nanos(limits::MAX_MIRROR_TIMEOUT),
        );
        let in_flight = self.int_in(
            &format!("{path}.max_in_flight"),
            rm.max_in_flight,
            defaults::MIRROR_MAX_IN_FLIGHT.into(),
            1,
            limits::MAX_MIRROR_IN_FLIGHT.into(),
        );
        let connections = self.int_in(
            &format!("{path}.max_connections"),
            rm.max_connections,
            defaults::MIRROR_MAX_CONNECTIONS.into(),
            1,
            limits::MAX_MIRROR_CONNECTIONS.into(),
        );
        let batch = rm.batch.as_ref().map(|rb| {
            let max_batch = self.int_in(
                &format!("{path}.batch.max_batch"),
                rb.max_batch,
                defaults::MIRROR_MAX_BATCH.into(),
                1,
                limits::MAX_MIRROR_BATCH.into(),
            );
            let window = self.dur_in(
                &format!("{path}.batch.window"),
                rb.window,
                nanos(defaults::MIRROR_BATCH_WINDOW),
                nanos(limits::MIN_MIRROR_BATCH_WINDOW),
                nanos(limits::MAX_MIRROR_BATCH_WINDOW),
            );
            // A batch's copies share the mirror's timeout from its first
            // copy, so a window as long would leave them no time.
            if max_batch > 1 && window >= timeout {
                self.add(
                    format!("{path}.batch.window"),
                    "must be shorter than the mirror's timeout",
                );
            }
            MirrorBatch {
                max_batch: narrow(max_batch),
                window: to_std(window),
            }
        });
        Mirror {
            cluster: rm.cluster.clone(),
            sample_per_million: narrow(sample),
            max_body_bytes: narrow(body),
            timeout: to_std(timeout),
            max_in_flight: narrow(in_flight),
            max_connections: narrow(connections),
            shadow_host_suffix: rm.shadow_host_suffix.unwrap_or(true),
            batch,
        }
    }

    /// Header (`headers` set) or query parameter conditions.
    fn value_matches(
        &mut self,
        path: &str,
        raw: Option<&[RawValueMatch]>,
        headers: bool,
    ) -> Vec<ValueMatch> {
        let raw = raw.unwrap_or_default();
        if raw.len() > limits::MAX_ROUTE_CONDITIONS {
            self.add(
                path,
                format!("at most {} conditions", limits::MAX_ROUTE_CONDITIONS),
            );
        }
        let mut out = Vec::with_capacity(raw.len());
        for (j, rm) in raw.iter().enumerate() {
            let at = format!("{path}[{j}]");
            let mut name = rm.name.clone();
            if name.is_empty() {
                self.add(format!("{at}.name"), "is required");
            } else if name.len() > limits::MAX_PATTERN_LEN {
                self.add(
                    format!("{at}.name"),
                    format!("must be at most {} characters", limits::MAX_PATTERN_LEN),
                );
            } else if headers {
                match http::HeaderName::from_bytes(name.as_bytes()) {
                    Ok(h) => name = h.as_str().to_owned(),
                    Err(_) => self.add(
                        format!("{at}.name"),
                        format!("{} is not a header name", go::quote(&name)),
                    ),
                }
            }
            let mut tests = Vec::new();
            for (key, v, make) in [
                (
                    "exact",
                    &rm.exact,
                    ValueTest::Exact as fn(String) -> ValueTest,
                ),
                ("prefix", &rm.prefix, ValueTest::Prefix),
                ("suffix", &rm.suffix, ValueTest::Suffix),
                ("contains", &rm.contains, ValueTest::Contains),
                ("regex", &rm.regex, ValueTest::Regex),
            ] {
                let Some(v) = v else { continue };
                if v.len() > limits::MAX_PATTERN_LEN {
                    self.add(
                        format!("{at}.{key}"),
                        format!("must be at most {} characters", limits::MAX_PATTERN_LEN),
                    );
                }
                if key == "regex"
                    && let Err(e) = check_regex(v, rm.ignore_case)
                {
                    self.add(format!("{at}.regex"), e);
                }
                tests.push(make(v.clone()));
            }
            if rm.present {
                tests.push(ValueTest::Present);
            }
            if rm.absent {
                tests.push(ValueTest::Absent);
            }
            if let Some(range) = &rm.range {
                match (range.start, range.end) {
                    (Some(start), Some(end)) if start < end => {
                        tests.push(ValueTest::Range { start, end });
                    }
                    (Some(_), Some(_)) => {
                        self.add(format!("{at}.range"), "start must be below end");
                        tests.push(ValueTest::Range { start: 0, end: 1 });
                    }
                    _ => {
                        self.add(format!("{at}.range"), "needs start and end");
                        tests.push(ValueTest::Range { start: 0, end: 1 });
                    }
                }
            }
            let test = match tests.len() {
                1 => tests.remove(0),
                0 => {
                    self.add(
                        &at,
                        "needs one of exact, prefix, suffix, contains, regex, present, absent and range",
                    );
                    ValueTest::Present
                }
                _ => {
                    self.add(
                        &at,
                        "set only one of exact, prefix, suffix, contains, regex, present, absent and range",
                    );
                    tests.remove(0)
                }
            };
            out.push(ValueMatch {
                name,
                test,
                ignore_case: rm.ignore_case,
                invert: rm.invert,
                missing_as_empty: rm.missing_as_empty,
            });
        }
        out
    }

    fn weighted(
        &mut self,
        path: &str,
        rw: &RawWeightedClusters,
        clusters: &HashSet<String>,
    ) -> WeightedClusters {
        let raw = rw.clusters.as_deref().unwrap_or_default();
        if raw.is_empty() {
            self.add(
                format!("{path}.clusters"),
                "at least one cluster is required",
            );
        }
        if raw.len() > limits::MAX_WEIGHTED_CLUSTERS {
            self.add(
                format!("{path}.clusters"),
                format!("at most {} clusters", limits::MAX_WEIGHTED_CLUSTERS),
            );
        }
        let mut out = WeightedClusters {
            clusters: Vec::with_capacity(raw.len()),
            cohort: None,
            salt: rw.salt.clone(),
        };
        let mut total = 0u64;
        for (j, rc) in raw.iter().enumerate() {
            let at = format!("{path}.clusters[{j}]");
            if !clusters.contains(&rc.name) {
                self.add(
                    format!("{at}.name"),
                    format!("unknown cluster {}", go::quote(&rc.name)),
                );
            } else if out.clusters.iter().any(|c| c.name == rc.name) {
                self.add(
                    format!("{at}.name"),
                    format!("duplicate cluster {}", go::quote(&rc.name)),
                );
            }
            let Some(w) = rc.weight else {
                self.add(format!("{at}.weight"), "is required");
                continue;
            };
            let weight = self.int_in(
                &format!("{at}.weight"),
                Some(w),
                0,
                0,
                i64::from(limits::MAX_SPLIT_WEIGHT),
            );
            let weight: u32 = narrow(weight);
            total += u64::from(weight);
            out.clusters.push(WeightedCluster {
                name: rc.name.clone(),
                weight,
            });
        }
        if !raw.is_empty() && total == 0 && raw.iter().all(|c| c.weight.is_some()) {
            self.add(format!("{path}.clusters"), "the weights add up to zero");
        }
        if out.salt.len() > limits::MAX_SALT_LEN {
            self.add(
                format!("{path}.salt"),
                format!("must be at most {} characters", limits::MAX_SALT_LEN),
            );
        }
        if let Some(rc) = &rw.cohort {
            let at = format!("{path}.cohort");
            let set = [
                !rc.header.is_empty(),
                !rc.cookie.is_empty(),
                rc.client_address,
            ];
            if set.iter().filter(|&&s| s).count() != 1 {
                self.add(&at, "set exactly one of header, cookie and client_address");
            } else if !rc.header.is_empty() {
                match http::HeaderName::from_bytes(rc.header.as_bytes()) {
                    Ok(h) => out.cohort = Some(Cohort::Header(h.as_str().to_owned())),
                    Err(_) => self.add(
                        format!("{at}.header"),
                        format!("{} is not a header name", go::quote(&rc.header)),
                    ),
                }
            } else if !rc.cookie.is_empty() {
                if rc.cookie.len() > limits::MAX_PATTERN_LEN
                    || rc
                        .cookie
                        .bytes()
                        .any(|b| b == b'=' || b == b';' || b == b',' || b <= b' ' || b >= 0x7f)
                {
                    self.add(
                        format!("{at}.cookie"),
                        format!("{} is not a cookie name", go::quote(&rc.cookie)),
                    );
                } else {
                    out.cohort = Some(Cohort::Cookie(rc.cookie.clone()));
                }
            } else {
                out.cohort = Some(Cohort::ClientAddress);
            }
        }
        out
    }

    fn tls(&mut self, path: &str, rt: &RawTls) -> Tls {
        let min_version = match rt.min_version.as_str() {
            "" | "1.2" => TlsVersion::Tls12,
            "1.3" => TlsVersion::Tls13,
            _ => {
                self.add(format!("{path}.min_version"), r#"must be "1.2" or "1.3""#);
                TlsVersion::Tls12
            }
        };
        let mut cipher_suites = match (&rt.cipher_suites, rt.cipher_policy.as_str()) {
            (Some(_), policy) if !policy.is_empty() => {
                self.add(
                    format!("{path}.cipher_suites"),
                    "cannot be combined with cipher_policy",
                );
                Some(Vec::new())
            }
            (Some(names), _) => Some(self.cipher_suites(&format!("{path}.cipher_suites"), names)),
            (None, "" | "modern") => Some(MODERN.iter().map(|&id| suite_by_id(id)).collect()),
            (None, "compatible") => Some(COMPATIBLE.iter().map(|&id| suite_by_id(id)).collect()),
            (None, _) => {
                self.add(
                    format!("{path}.cipher_policy"),
                    r#"must be "modern" or "compatible""#,
                );
                Some(Vec::new())
            }
        };
        if min_version == TlsVersion::Tls13 {
            if !rt.cipher_policy.is_empty() || rt.cipher_suites.is_some() {
                self.add(
                    format!("{path}.min_version"),
                    "TLS 1.3 suites are not configurable; drop cipher_policy and cipher_suites",
                );
            }
            cipher_suites = None;
        }
        let handshake_timeout = self.dur_in(
            &format!("{path}.handshake_timeout"),
            rt.handshake_timeout,
            nanos(defaults::HANDSHAKE_TIMEOUT),
            nanos(limits::MIN_HANDSHAKE_TIMEOUT),
            nanos(limits::MAX_HANDSHAKE_TIMEOUT),
        );
        let max_concurrent_handshakes = self.int_in(
            &format!("{path}.max_concurrent_handshakes"),
            rt.max_concurrent_handshakes,
            defaults::MAX_CONCURRENT_HANDSHAKES.into(),
            1,
            limits::MAX_CONCURRENT_HANDSHAKE_CAP.into(),
        );

        if !rt.ocsp_responder.is_empty() && !rt.ocsp_responder.starts_with("http://") {
            self.add(format!("{path}.ocsp_responder"), "must be an http:// URL");
        }
        let certs = rt.certificates.as_deref().unwrap_or_default();
        if certs.is_empty() && rt.acme.is_none() {
            self.add(
                format!("{path}.certificates"),
                "at least one certificate is required",
            );
        }
        if certs.len() > limits::MAX_CERTIFICATES {
            self.add(
                format!("{path}.certificates"),
                format!("at most {} certificates", limits::MAX_CERTIFICATES),
            );
        }
        let mut certificates = Vec::new();
        for (i, rc) in certs.iter().enumerate() {
            let cp = format!("{path}.certificates[{i}]");
            if rc.cert_file.is_empty() {
                self.add(format!("{cp}.cert_file"), "is required");
            }
            if rc.key_file.is_empty() {
                self.add(format!("{cp}.key_file"), "is required");
            }
            let mut server_names = None;
            if let Some(names) = &rc.server_names {
                if names.is_empty() {
                    self.add(
                        format!("{cp}.server_names"),
                        "must not be empty; omit it to use the certificate's names",
                    );
                }
                if names.len() > limits::MAX_SERVER_NAMES_PER_CERT {
                    self.add(
                        format!("{cp}.server_names"),
                        format!("at most {} names", limits::MAX_SERVER_NAMES_PER_CERT),
                    );
                }
                let mut kept = Vec::new();
                for (j, n) in names.iter().enumerate() {
                    let n = go::to_lower(n);
                    if n == "*" || check_host_pattern(&n).is_err() {
                        self.add(
                            format!("{cp}.server_names[{j}]"),
                            format!("{} must be a host name or *.suffix", go::quote(&n)),
                        );
                        continue;
                    }
                    kept.push(n);
                }
                server_names = Some(kept);
            }
            certificates.push(Certificate {
                cert_file: rc.cert_file.clone(),
                key_file: rc.key_file.clone(),
                server_names,
            });
        }
        Tls {
            certificates,
            min_version,
            cipher_suites,
            handshake_timeout: to_std(handshake_timeout),
            max_concurrent_handshakes: narrow(max_concurrent_handshakes),
            strict_sni: rt.strict_sni,
            ocsp: Ocsp {
                stapling: rt.ocsp_stapling.unwrap_or(true),
                responder: (!rt.ocsp_responder.is_empty()).then(|| rt.ocsp_responder.clone()),
            },
            acme: rt
                .acme
                .as_ref()
                .map(|a| self.acme(&format!("{path}.acme"), a)),
            client_auth: rt.client_auth.as_ref().map(|a| {
                if a.ca_file.is_empty() {
                    self.add(format!("{path}.client_auth.ca_file"), "is required");
                }
                ClientAuth {
                    ca_file: a.ca_file.clone(),
                    required: a.required.unwrap_or(true),
                }
            }),
        }
    }

    fn http2(&mut self, path: &str, raw: &RawHttp2) -> Http2 {
        let d = Http2::default();
        let mut int = |name: &str, v: Option<i64>, def: u32, lo: i64, hi: i64| {
            narrow::<u32>(self.int_in(&format!("{path}.{name}"), v, def.into(), lo, hi))
        };
        let h = Http2 {
            max_concurrent_streams: int(
                "max_concurrent_streams",
                raw.max_concurrent_streams,
                d.max_concurrent_streams,
                1,
                limits::H2_MAX_CONCURRENT_STREAMS,
            ),
            initial_stream_window: int(
                "initial_stream_window",
                raw.initial_stream_window,
                d.initial_stream_window,
                limits::H2_MIN_WINDOW,
                limits::H2_MAX_WINDOW,
            ),
            initial_connection_window: int(
                "initial_connection_window",
                raw.initial_connection_window,
                d.initial_connection_window,
                limits::H2_MIN_WINDOW,
                limits::H2_MAX_WINDOW,
            ),
            max_frame_size: int(
                "max_frame_size",
                raw.max_frame_size,
                d.max_frame_size,
                limits::H2_MIN_FRAME_SIZE,
                limits::H2_MAX_FRAME_SIZE,
            ),
            max_header_list_size: int(
                "max_header_list_size",
                raw.max_header_list_size,
                d.max_header_list_size,
                limits::H2_MIN_HEADER_LIST_SIZE,
                limits::H2_MAX_HEADER_LIST_SIZE,
            ),
            cleartext: raw.cleartext,
            adaptive_window: raw.adaptive_window,
        };
        if h.initial_connection_window < h.initial_stream_window {
            self.add(
                format!("{path}.initial_connection_window"),
                "must be at least initial_stream_window",
            );
        }
        h
    }

    fn cipher_suites(&mut self, path: &str, names: &[String]) -> Vec<CipherSuite> {
        if names.is_empty() {
            self.add(path, "must not be empty");
            return Vec::new();
        }
        let mut out: Vec<CipherSuite> = Vec::new();
        for (i, n) in names.iter().enumerate() {
            let at = format!("{path}[{i}]");
            match SECURE_SUITES.iter().find(|(s, _)| s.name == n) {
                None => self.add(
                    at,
                    format!("{} is not a supported secure cipher suite", go::quote(n)),
                ),
                Some((_, true)) => self.add(
                    at,
                    format!(
                        "{} is a TLS 1.3 suite; those are always enabled",
                        go::quote(n)
                    ),
                ),
                Some((s, false)) if out.contains(s) => {
                    self.add(at, format!("duplicate cipher suite {}", go::quote(n)));
                }
                Some(&(s, false)) => out.push(s),
            }
        }
        out
    }

    fn cluster(&mut self, path: &str, rc: &RawCluster) -> Cluster {
        if !valid_name(&rc.name) {
            self.add(
                format!("{path}.name"),
                "must be 1 to 64 characters from A-Z a-z 0-9 . _ -",
            );
        }
        let policy = match rc.policy.as_str() {
            "" | "round_robin" => Policy::RoundRobin,
            "least_loaded" => Policy::LeastLoaded,
            "maglev" => Policy::Maglev,
            _ => {
                self.add(
                    format!("{path}.policy"),
                    "must be round_robin, least_loaded or maglev",
                );
                Policy::RoundRobin
            }
        };
        let mut hash_header = None;
        if policy == Policy::Maglev {
            if valid_token(&rc.hash_header) {
                hash_header = Some(go::canonical_header_key(&rc.hash_header));
            } else {
                self.add(
                    format!("{path}.hash_header"),
                    "is required for maglev and must be a valid header name",
                );
            }
        } else if !rc.hash_header.is_empty() {
            self.add(
                format!("{path}.hash_header"),
                "is only used with the maglev policy",
            );
        }

        let raw_endpoints = rc.endpoints.as_deref().unwrap_or_default();
        let discovery = rc
            .discovery
            .as_ref()
            .map(|d| self.discovery(&format!("{path}.discovery"), d));
        if raw_endpoints.is_empty() && discovery.is_none() {
            self.add(
                format!("{path}.endpoints"),
                "at least one endpoint is required",
            );
        }
        if raw_endpoints.len() > limits::MAX_ENDPOINTS {
            self.add(
                format!("{path}.endpoints"),
                format!("at most {} endpoints", limits::MAX_ENDPOINTS),
            );
        }
        let mut addrs = HashSet::new();
        let mut endpoints = Vec::new();
        for (i, re) in raw_endpoints.iter().enumerate() {
            let ep = format!("{path}.endpoints[{i}]");
            if let Err(e) = check_endpoint_address(&re.address) {
                self.add(format!("{ep}.address"), e);
            }
            if !addrs.insert(re.address.as_str()) {
                self.add(
                    format!("{ep}.address"),
                    format!("duplicate address {}", go::quote(&re.address)),
                );
            }
            let weight = self.int_in(
                &format!("{ep}.weight"),
                re.weight,
                1,
                1,
                limits::MAX_WEIGHT.into(),
            );
            let priority = self.int_in(
                &format!("{ep}.priority"),
                re.priority,
                0,
                0,
                limits::MAX_PRIORITY.into(),
            );
            endpoints.push(Endpoint {
                address: re.address.clone(),
                weight: narrow(weight),
                priority: narrow(priority),
            });
        }

        let connect_timeout = self.dur_in(
            &format!("{path}.connect_timeout"),
            rc.connect_timeout,
            nanos(defaults::CONNECT_TIMEOUT),
            MS,
            MINUTE,
        );
        let timeout = self.dur_in(
            &format!("{path}.timeout"),
            rc.timeout,
            nanos(defaults::TIMEOUT),
            0,
            HOUR,
        );
        let max_requests = self.int_in(
            &format!("{path}.max_requests"),
            rc.max_requests,
            defaults::MAX_REQUESTS.into(),
            1,
            1_000_000,
        );
        let panic_threshold = self.int_in(
            &format!("{path}.panic_threshold_percent"),
            rc.panic_threshold_percent,
            defaults::PANIC_THRESHOLD_PERCENT.into(),
            0,
            100,
        );
        let health_check = rc
            .health_check
            .as_ref()
            .map(|h| self.health_check(&format!("{path}.health_check"), h));
        let outlier_detection = rc
            .outlier_detection
            .as_ref()
            .map(|o| self.outlier(&format!("{path}.outlier_detection"), o));
        let retry = rc
            .retry
            .as_ref()
            .map(|r| self.retry(&format!("{path}.retry"), r, timeout));
        Cluster {
            name: rc.name.clone(),
            policy,
            hash_header,
            endpoints,
            connect_timeout: to_std(connect_timeout),
            timeout: to_std(timeout),
            max_requests: narrow(max_requests),
            panic_threshold_percent: narrow(panic_threshold),
            health_check,
            outlier_detection,
            retry,
            allowed_clients: rc
                .allowed_clients
                .as_ref()
                .map(|list| self.allowed_clients(&format!("{path}.allowed_clients"), list)),
            tls: rc
                .tls
                .as_ref()
                .map(|t| self.upstream_tls(&format!("{path}.tls"), t)),
            protocol: match rc.protocol.as_str() {
                "" | "http1" => UpstreamProtocol::Http1,
                "http2" => UpstreamProtocol::Http2,
                "auto" => UpstreamProtocol::Auto,
                other => {
                    self.add(
                        format!("{path}.protocol"),
                        format!(
                            "unknown protocol {}; use http1, http2 or auto",
                            go::quote(other)
                        ),
                    );
                    UpstreamProtocol::Http1
                }
            },
            discovery,
        }
    }

    fn discovery(&mut self, path: &str, d: &raw::RawDiscovery) -> Discovery {
        let raw_sources = d.sources.as_deref().unwrap_or_default();
        if raw_sources.is_empty() {
            self.add(format!("{path}.sources"), "at least one source is required");
        }
        if raw_sources.len() > limits::MAX_DISCOVERY_SOURCES {
            self.add(
                format!("{path}.sources"),
                format!("at most {} sources", limits::MAX_DISCOVERY_SOURCES),
            );
        }
        let mut sources = Vec::new();
        for (i, rs) in raw_sources.iter().enumerate() {
            let at = format!("{path}.sources[{i}]");
            let set = [
                !rs.dns.is_empty(),
                !rs.srv.is_empty(),
                !rs.file.is_empty(),
                rs.kubernetes.is_some(),
                rs.delta.is_some(),
            ]
            .iter()
            .filter(|s| **s)
            .count();
            if set != 1 {
                self.add(
                    at,
                    "must name exactly one of dns, srv, file, kubernetes or delta",
                );
                continue;
            }
            let source = if !rs.dns.is_empty() {
                if let Err(e) = check_dns_target(&rs.dns) {
                    self.add(format!("{at}.dns"), e);
                }
                DiscoverySource::Dns(rs.dns.clone())
            } else if !rs.srv.is_empty() {
                if !valid_srv_name(rs.srv.trim_end_matches('.')) {
                    self.add(
                        format!("{at}.srv"),
                        format!(
                            "{} is not a DNS name: labels of 1 to 63 characters from A-Z a-z 0-9 _ -",
                            go::quote(&rs.srv)
                        ),
                    );
                }
                DiscoverySource::Srv(rs.srv.clone())
            } else if !rs.file.is_empty() {
                DiscoverySource::File(rs.file.clone())
            } else if let Some(d) = &rs.delta {
                let https = d.url.starts_with("https://");
                if let Err(e) = check_feed_url(&d.url) {
                    self.add(format!("{at}.delta.url"), e);
                }
                if https && d.ca_file.is_empty() {
                    self.add(
                        format!("{at}.delta.ca_file"),
                        "is required with an https:// url",
                    );
                }
                if !https && !d.token_file.is_empty() {
                    self.add(
                        format!("{at}.delta.url"),
                        "must be https:// to send a token",
                    );
                }
                let opt = |s: &String| (!s.is_empty()).then(|| s.clone());
                DiscoverySource::Delta(DeltaSource {
                    url: d.url.clone(),
                    ca_file: opt(&d.ca_file),
                    token_file: opt(&d.token_file),
                })
            } else {
                let k = rs.kubernetes.as_ref().expect("counted above");
                for (field, value) in [("namespace", &k.namespace), ("service", &k.service)] {
                    if !valid_dns_label(value) {
                        self.add(
                            format!("{at}.kubernetes.{field}"),
                            "must be a DNS label: 1 to 63 characters from a-z 0-9 -",
                        );
                    }
                }
                if !k.port.is_empty() && !valid_dns_label(&k.port) {
                    self.add(
                        format!("{at}.kubernetes.port"),
                        "must be a port name: 1 to 63 characters from a-z 0-9 -",
                    );
                }
                let opt = |s: &String| (!s.is_empty()).then(|| s.clone());
                let https = k.api_server.starts_with("https://");
                if k.api_server.is_empty() {
                    for (field, value) in [
                        ("ca_file", &k.ca_file),
                        ("token_file", &k.token_file),
                        ("cert_file", &k.cert_file),
                        ("key_file", &k.key_file),
                    ] {
                        if !value.is_empty() {
                            self.add(
                                format!("{at}.kubernetes.{field}"),
                                "is only used with api_server",
                            );
                        }
                    }
                } else {
                    if let Err(e) = check_server_url(&k.api_server) {
                        self.add(format!("{at}.kubernetes.api_server"), e);
                    }
                    if https && k.ca_file.is_empty() {
                        self.add(
                            format!("{at}.kubernetes.ca_file"),
                            "is required with an https:// api_server",
                        );
                    }
                    if !https && !(k.token_file.is_empty() && k.cert_file.is_empty()) {
                        self.add(
                            format!("{at}.kubernetes.api_server"),
                            "must be https:// to send a token or a client certificate",
                        );
                    }
                    if k.cert_file.is_empty() != k.key_file.is_empty() {
                        self.add(
                            format!("{at}.kubernetes.cert_file"),
                            "cert_file and key_file go together",
                        );
                    }
                }
                DiscoverySource::Kubernetes(KubernetesSource {
                    namespace: k.namespace.clone(),
                    service: k.service.clone(),
                    port: opt(&k.port),
                    api_server: opt(&k.api_server),
                    ca_file: opt(&k.ca_file),
                    token_file: opt(&k.token_file),
                    cert_file: opt(&k.cert_file),
                    key_file: opt(&k.key_file),
                })
            };
            if sources.contains(&source) {
                self.add(format!("{path}.sources[{i}]"), "is listed twice");
            }
            sources.push(source);
        }
        let mut dns_servers = Vec::new();
        for (i, a) in d
            .dns_servers
            .as_deref()
            .unwrap_or_default()
            .iter()
            .enumerate()
        {
            match a.parse::<std::net::SocketAddr>() {
                Ok(sa) if sa.port() != 0 => dns_servers.push(sa),
                _ => self.add(
                    format!("{path}.dns_servers[{i}]"),
                    format!("{} is not ip:port", go::quote(a)),
                ),
            }
        }
        Discovery {
            sources,
            dns_servers,
        }
    }

    fn acme(&mut self, path: &str, a: &raw::RawAcme) -> Acme {
        if !a.directory.starts_with("https://") {
            self.add(format!("{path}.directory"), "must be an https:// URL");
        }
        let contact = a.contact.clone().unwrap_or_default();
        for (i, c) in contact.iter().enumerate() {
            if !c.starts_with("mailto:") || c.len() <= 7 {
                self.add(format!("{path}.contact[{i}]"), "must be a mailto: URL");
            }
        }
        let domains: Vec<String> = a
            .domains
            .clone()
            .unwrap_or_default()
            .iter()
            .map(|d| go::to_lower(d))
            .collect();
        if domains.is_empty() {
            self.add(format!("{path}.domains"), "at least one domain is required");
        }
        if domains.len() > 100 {
            self.add(format!("{path}.domains"), "at most 100 domains");
        }
        for (i, d) in domains.iter().enumerate() {
            let name = d.strip_prefix("*.").unwrap_or(d);
            if check_hostname(name).is_err() {
                self.add(
                    format!("{path}.domains[{i}]"),
                    format!("{} must be a host name or *.suffix", go::quote(d)),
                );
            }
        }
        if a.state_dir.is_empty() {
            self.add(format!("{path}.state_dir"), "is required");
        }
        let challenge = match a.challenge.as_str() {
            "" | "http-01" => AcmeChallenge::Http01,
            "tls-alpn-01" => AcmeChallenge::TlsAlpn01,
            "dns-01" => AcmeChallenge::Dns01,
            other => {
                self.add(
                    format!("{path}.challenge"),
                    format!(
                        "{} must be http-01, tls-alpn-01 or dns-01",
                        go::quote(other)
                    ),
                );
                AcmeChallenge::Http01
            }
        };
        let wildcard = domains.iter().any(|d| d.starts_with("*."));
        if wildcard && challenge != AcmeChallenge::Dns01 {
            self.add(
                format!("{path}.domains"),
                "wildcard names can only be validated with dns-01",
            );
        }
        if challenge == AcmeChallenge::Http01 && a.http_listen.is_empty() {
            self.add(format!("{path}.http_listen"), "is required for http-01");
        }
        let dns_hook = a.dns_hook.clone().filter(|h| !h.is_empty());
        if challenge == AcmeChallenge::Dns01 && dns_hook.is_none() {
            self.add(format!("{path}.dns_hook"), "is required for dns-01");
        }
        let opt = |s: &String| (!s.is_empty()).then(|| s.clone());
        Acme {
            directory: a.directory.clone(),
            contact,
            domains,
            challenge,
            state_dir: a.state_dir.clone(),
            ca_file: opt(&a.ca_file),
            http_listen: opt(&a.http_listen),
            dns_hook,
        }
    }

    fn allowed_clients(&mut self, path: &str, list: &[String]) -> Vec<String> {
        if list.is_empty() {
            self.add(path, "must not be empty; omit it to admit every client");
        }
        for (i, p) in list.iter().enumerate() {
            let ok = if let Some(name) = p.strip_prefix("dns:") {
                check_hostname(name).is_ok()
            } else {
                p.get(..9)
                    .is_some_and(|s| s.eq_ignore_ascii_case("spiffe://"))
                    && p.len() > 9
            };
            if !ok {
                self.add(
                    format!("{path}[{i}]"),
                    format!(
                        "{} must be a spiffe:// ID, a spiffe:// prefix ending in /*, or dns:<name>",
                        go::quote(p)
                    ),
                );
            }
        }
        list.to_vec()
    }

    fn upstream_tls(&mut self, path: &str, t: &raw::RawUpstreamTls) -> UpstreamTls {
        if t.ca_file.is_empty() {
            self.add(format!("{path}.ca_file"), "is required");
        }
        if t.cert_file.is_empty() != t.key_file.is_empty() {
            self.add(
                format!("{path}.cert_file"),
                "cert_file and key_file go together",
            );
        }
        if !t.server_name.is_empty() && check_hostname(&t.server_name).is_err() {
            self.add(format!("{path}.server_name"), "must be a host name");
        }
        let opt = |s: &String| (!s.is_empty()).then(|| s.clone());
        UpstreamTls {
            ca_file: t.ca_file.clone(),
            server_name: opt(&t.server_name),
            cert_file: opt(&t.cert_file),
            key_file: opt(&t.key_file),
        }
    }

    fn health_check(&mut self, hp: &str, h: &raw::RawHealth) -> HealthCheck {
        if let Err(e) = check_probe_path(&h.path) {
            self.add(format!("{hp}.path"), e);
        }
        if !h.host.is_empty()
            && check_endpoint_address(&h.host).is_err()
            && check_hostname(&h.host).is_err()
        {
            self.add(format!("{hp}.host"), "must be a host name or host:port");
        }
        let interval = self.dur_in(
            &format!("{hp}.interval"),
            h.interval,
            nanos(defaults::HEALTH_INTERVAL),
            10 * MS,
            HOUR,
        );
        let jitter = self.dur_in(&format!("{hp}.jitter"), h.jitter, 0, 0, HOUR);
        let timeout = self.dur_in(
            &format!("{hp}.timeout"),
            h.timeout,
            nanos(defaults::HEALTH_TIMEOUT).min(interval),
            MS,
            HOUR,
        );
        if timeout > interval {
            self.add(format!("{hp}.timeout"), "must not exceed interval");
        }
        if jitter > interval {
            self.add(format!("{hp}.jitter"), "must not exceed interval");
        }
        let healthy = self.int_in(
            &format!("{hp}.healthy_threshold"),
            h.healthy_threshold,
            defaults::HEALTHY_AFTER.into(),
            1,
            100,
        );
        let unhealthy = self.int_in(
            &format!("{hp}.unhealthy_threshold"),
            h.unhealthy_threshold,
            defaults::UNHEALTHY_AFTER.into(),
            1,
            100,
        );
        HealthCheck {
            path: h.path.clone(),
            host: h.host.clone(),
            interval: to_std(interval),
            jitter: to_std(jitter),
            timeout: to_std(timeout),
            healthy_threshold: narrow(healthy),
            unhealthy_threshold: narrow(unhealthy),
        }
    }

    fn outlier(&mut self, op: &str, o: &raw::RawOutlier) -> OutlierDetection {
        let failures = self.int_in(
            &format!("{op}.consecutive_gateway_failures"),
            o.consecutive_gateway_failures,
            defaults::CONSECUTIVE_GATEWAY_FAILURES.into(),
            0,
            1000,
        );
        let interval = self.dur_in(
            &format!("{op}.interval"),
            o.interval,
            nanos(defaults::OUTLIER_INTERVAL),
            10 * MS,
            HOUR,
        );
        let base = self.dur_in(
            &format!("{op}.base_ejection_time"),
            o.base_ejection_time,
            nanos(defaults::BASE_EJECTION_TIME),
            MS,
            HOUR,
        );
        let max = self.dur_in(
            &format!("{op}.max_ejection_time"),
            o.max_ejection_time,
            nanos(defaults::MAX_EJECTION_TIME).max(base),
            MS,
            24 * HOUR,
        );
        if max < base {
            self.add(
                format!("{op}.max_ejection_time"),
                "must not be less than base_ejection_time",
            );
        }
        let max_percent = self.int_in(
            &format!("{op}.max_ejection_percent"),
            o.max_ejection_percent,
            defaults::MAX_EJECTION_PERCENT.into(),
            0,
            100,
        );
        let min_hosts = self.int_in(
            &format!("{op}.success_rate_minimum_hosts"),
            o.success_rate_minimum_hosts,
            defaults::SUCCESS_RATE_MINIMUM_HOSTS.into(),
            0,
            limits::MAX_ENDPOINTS as i64,
        );
        let volume = self.int_in(
            &format!("{op}.success_rate_request_volume"),
            o.success_rate_request_volume,
            defaults::SUCCESS_RATE_REQUEST_VOLUME.into(),
            1,
            1_000_000,
        );
        let mut factor = defaults::SUCCESS_RATE_STDEV_FACTOR;
        if let Some(f) = o.success_rate_stdev_factor {
            if !(f > 0.0 && f <= 10.0) {
                self.add(
                    format!("{op}.success_rate_stdev_factor"),
                    "must be greater than 0 and at most 10",
                );
            }
            factor = f;
        }
        OutlierDetection {
            consecutive_gateway_failures: narrow(failures),
            interval: to_std(interval),
            base_ejection_time: to_std(base),
            max_ejection_time: to_std(max),
            max_ejection_percent: narrow(max_percent),
            success_rate_minimum_hosts: narrow(min_hosts),
            success_rate_request_volume: narrow(volume),
            success_rate_stdev_factor: factor,
        }
    }

    fn retry(&mut self, rp: &str, r: &raw::RawRetry, cluster_timeout: i64) -> Retry {
        let max_retries = self.int_in(
            &format!("{rp}.max_retries"),
            r.max_retries,
            defaults::MAX_RETRIES.into(),
            0,
            limits::MAX_RETRIES.into(),
        );
        let retry_on = match &r.retry_on {
            None => defaults::RETRY_ON.to_vec(),
            Some(statuses) => {
                let mut seen = HashSet::new();
                let mut out = Vec::new();
                for (i, &s) in statuses.iter().enumerate() {
                    if !(500..=599).contains(&s) {
                        self.add(format!("{rp}.retry_on[{i}]"), "must be a 5xx status");
                    }
                    if !seen.insert(s) {
                        self.add(
                            format!("{rp}.retry_on[{i}]"),
                            format!("duplicate status {s}"),
                        );
                    }
                    out.push(narrow(s));
                }
                out
            }
        };
        let per_try = self.dur_in(
            &format!("{rp}.per_try_timeout"),
            r.per_try_timeout,
            0,
            0,
            HOUR,
        );
        if cluster_timeout > 0 && per_try > cluster_timeout {
            self.add(
                format!("{rp}.per_try_timeout"),
                "must not exceed the cluster timeout",
            );
        }
        let backoff_base = self.dur_in(
            &format!("{rp}.backoff_base"),
            r.backoff_base,
            nanos(defaults::BACKOFF_BASE),
            MS,
            MINUTE,
        );
        let backoff_max = self.dur_in(
            &format!("{rp}.backoff_max"),
            r.backoff_max,
            nanos(defaults::BACKOFF_MAX).max(backoff_base),
            MS,
            MINUTE,
        );
        if backoff_max < backoff_base {
            self.add(
                format!("{rp}.backoff_max"),
                "must not be less than backoff_base",
            );
        }
        let mut max_body_bytes = defaults::RETRY_BODY_BYTES as i64;
        if let Some(b) = r.max_body_bytes {
            if b < 0 || b > limits::MAX_RETRY_BODY_BYTES as i64 {
                self.add(
                    format!("{rp}.max_body_bytes"),
                    format!("must be between 0 and {}", limits::MAX_RETRY_BODY_BYTES),
                );
            }
            max_body_bytes = b;
        }
        let mut budget = Budget {
            ratio: defaults::BUDGET_RATIO,
            min_per_second: defaults::BUDGET_MIN_PER_SECOND,
            window: defaults::BUDGET_WINDOW,
        };
        if let Some(b) = &r.budget {
            let bp = format!("{rp}.budget");
            if let Some(ratio) = b.ratio {
                if !(0.0..=1.0).contains(&ratio) {
                    self.add(format!("{bp}.ratio"), "must be between 0 and 1");
                }
                budget.ratio = ratio;
            }
            let min = self.int_in(
                &format!("{bp}.min_per_second"),
                b.min_per_second,
                defaults::BUDGET_MIN_PER_SECOND.into(),
                0,
                100_000,
            );
            budget.min_per_second = narrow(min);
            let window = self.dur_in(
                &format!("{bp}.window"),
                b.window,
                nanos(defaults::BUDGET_WINDOW),
                SECOND,
                MINUTE,
            );
            if window % SECOND != 0 {
                self.add(format!("{bp}.window"), "must be a whole number of seconds");
            }
            budget.window = to_std(window);
        }
        Retry {
            max_retries: narrow(max_retries),
            retry_on,
            per_try_timeout: to_std(per_try),
            backoff_base: to_std(backoff_base),
            backoff_max: to_std(backoff_max),
            max_body_bytes: narrow(max_body_bytes),
            budget,
        }
    }
}

fn nanos(d: Duration) -> i64 {
    i64::try_from(d.as_nanos()).unwrap_or(i64::MAX)
}

/// 1 to 64 characters from `A-Z a-z 0-9 . _ -`.
fn valid_name(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-'))
}

/// An RFC 9110 token of at most 64 bytes.
fn valid_token(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&c))
}

fn check_listen(addr: &str) -> Result<(), String> {
    let (host, port) =
        go::split_host_port(addr).map_err(|_| format!("{} is not host:port", go::quote(addr)))?;
    check_port(port, true)?;
    if host.is_empty() || host == "localhost" || go::parse_addr(host).is_some() {
        return Ok(());
    }
    Err(format!(
        "listen host {} must be an IP address, localhost or empty",
        go::quote(host)
    ))
}

/// A canonical decimal port: no sign, no leading zeros, at most 65535.
fn check_port(port: &str, allow_zero: bool) -> Result<(), String> {
    let canonical = !port.is_empty()
        && port.bytes().all(|c| c.is_ascii_digit())
        && (port == "0" || !port.starts_with('0'));
    match port.parse::<u32>() {
        Ok(n) if canonical && n <= 65535 && (n != 0 || allow_zero) => Ok(()),
        _ => Err(format!(
            "port {} must be a number between 1 and 65535",
            go::quote(port)
        )),
    }
}

fn check_endpoint_address(addr: &str) -> Result<(), String> {
    let (host, port) =
        go::split_host_port(addr).map_err(|_| format!("{} is not host:port", go::quote(addr)))?;
    check_port(port, false)?;
    if go::parse_addr(host).is_some() {
        return Ok(());
    }
    check_hostname(host)
}

/// A DNS name made of letters, digits and hyphens.
/// A `dns` source: a host name and a nonzero port.
fn check_dns_target(t: &str) -> Result<(), String> {
    let (host, port) =
        go::split_host_port(t).map_err(|_| format!("{} is not host:port", go::quote(t)))?;
    check_port(port, false)?;
    check_hostname(host.trim_end_matches('.'))
}

/// An SRV name such as `_http._tcp.api.internal`: host name labels that
/// may also hold underscores, at most 253 characters in all.
fn valid_srv_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 253
        && s.split('.').all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && l.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        })
}

/// A server's URL: `http://` or `https://` and `host:port`, nothing more.
fn check_server_url(u: &str) -> Result<(), String> {
    let rest = u
        .strip_prefix("https://")
        .or_else(|| u.strip_prefix("http://"))
        .ok_or_else(|| format!("{} must be an http:// or https:// URL", go::quote(u)))?;
    let rest = rest.trim_end_matches('/');
    if rest.contains(['/', '@', '?', '#']) || check_endpoint_address(rest).is_err() {
        return Err(format!("{} must be scheme://host:port", go::quote(u)));
    }
    Ok(())
}

/// A delta feed's URL: `http://` or `https://`, `host:port`, and a path.
fn check_feed_url(u: &str) -> Result<(), String> {
    let rest = u
        .strip_prefix("https://")
        .or_else(|| u.strip_prefix("http://"))
        .ok_or_else(|| format!("{} must be an http:// or https:// URL", go::quote(u)))?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') || check_endpoint_address(authority).is_err() {
        return Err(format!("{} must name host:port and no user", go::quote(u)));
    }
    if u.len() > 2048
        || u.chars()
            .any(|c| c.is_ascii_control() || c == ' ' || c == '#')
    {
        return Err(format!("{} is not a valid URL", go::quote(u)));
    }
    Ok(())
}

/// A Kubernetes namespace, Service or port name (an RFC 1123 label).
fn valid_dns_label(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 63
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
}

fn check_hostname(h: &str) -> Result<(), String> {
    if h.is_empty() || h.len() > 253 {
        return Err(format!("host {} must be 1 to 253 characters", go::quote(h)));
    }
    let valid = h.split('.').all(|label| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
    });
    if valid {
        Ok(())
    } else {
        Err(format!("host {} is not a valid DNS name", go::quote(h)))
    }
}

fn check_host_pattern(h: &str) -> Result<(), String> {
    if h == "*" {
        return Ok(());
    }
    if let Some(rest) = h.strip_prefix("*.") {
        return check_hostname(rest)
            .map_err(|_| format!("{} must be *, a host name, or *.suffix", go::quote(h)));
    }
    check_hostname(h).map_err(|_| {
        format!(
            "{} must be *, a host name, or *.suffix (no port)",
            go::quote(h)
        )
    })
}

/// A regex the proxy compiles as it does a route's: anchored at both ends,
/// on bytes, with the compiled program capped.
fn check_regex(pattern: &str, ignore_case: bool) -> Result<(), String> {
    if pattern.len() > limits::MAX_PATTERN_LEN {
        return Err(format!(
            "must be at most {} characters",
            limits::MAX_PATTERN_LEN
        ));
    }
    regex::bytes::RegexBuilder::new(&format!(r"\A(?:{pattern})\z"))
        .case_insensitive(ignore_case)
        .size_limit(limits::MAX_REGEX_PROGRAM_BYTES)
        .build()
        .map(drop)
        .map_err(|e| match e {
            regex::Error::CompiledTooBig(_) => format!(
                "compiles to more than {} bytes",
                limits::MAX_REGEX_PROGRAM_BYTES
            ),
            e => format!("is not a valid regex: {}", e.to_string().trim()),
        })
}

/// What makes two routes with conditions the same: their host and every
/// condition, with methods as a set. The later of two such routes can
/// never match.
#[derive(PartialEq, Eq)]
struct ConditionKey {
    host: String,
    path: (String, String, String, bool),
    methods: Vec<String>,
    headers: Vec<ValueMatch>,
    query: Vec<ValueMatch>,
}

impl ConditionKey {
    fn of(r: &Route) -> ConditionKey {
        let mut methods = r.methods.clone();
        methods.sort();
        ConditionKey {
            host: r.host.clone(),
            path: (
                r.path_prefix.clone(),
                r.path.clone(),
                r.path_regex.clone(),
                r.ignore_case,
            ),
            methods,
            headers: r.headers.clone(),
            query: r.query.clone(),
        }
    }
}

/// An absolute path without empty, `.` or `..` segments, so the prefix can
/// be compared with cleaned request paths.
fn check_path_prefix(p: &str) -> Result<(), String> {
    if p.len() > limits::MAX_PATH_PREFIX_LEN {
        return Err(format!(
            "must be at most {} characters",
            limits::MAX_PATH_PREFIX_LEN
        ));
    }
    let Some(rest) = p.strip_prefix('/') else {
        return Err(r#"must start with "/""#.to_owned());
    };
    if p.bytes()
        .any(|c| c <= b' ' || matches!(c, 0x7f | b'?' | b'#' | b'%' | b'\\'))
    {
        return Err(
            "must not contain spaces, control characters, ?, #, % or backslashes".to_owned(),
        );
    }
    let segs: Vec<&str> = rest.split('/').collect();
    let bad = segs
        .iter()
        .enumerate()
        .any(|(i, &s)| s == "." || s == ".." || (s.is_empty() && i != segs.len() - 1));
    if bad {
        return Err(r#"must not contain empty, "." or ".." segments"#.to_owned());
    }
    Ok(())
}

fn check_probe_path(p: &str) -> Result<(), String> {
    if !p.starts_with('/') || p.len() > limits::MAX_PATH_PREFIX_LEN {
        return Err(format!(
            r#"must start with "/" and be at most {} characters"#,
            limits::MAX_PATH_PREFIX_LEN
        ));
    }
    if p.bytes().any(|c| c <= b' ' || c == 0x7f || c == b'#') {
        return Err("must not contain spaces, control characters or #".to_owned());
    }
    Ok(())
}

/// A CIDR without host bits, or a single address without a zone.
pub(crate) fn parse_trusted_prefix(s: &str) -> Result<IpPrefix, String> {
    if let Some((addr, len)) = go::parse_prefix(s) {
        let masked = go::mask(addr, len);
        if masked != addr {
            let want = IpPrefix { addr: masked, len };
            return Err(format!(
                "{} has host bits set; did you mean {want}?",
                go::quote(s)
            ));
        }
        return Ok(IpPrefix { addr, len });
    }
    match go::parse_addr(s) {
        Some(a) if a.zone.is_none() => Ok(IpPrefix {
            addr: a.ip,
            len: if a.ip.is_ipv4() { 32 } else { 128 },
        }),
        _ => Err(format!("{} is not an IP address or CIDR", go::quote(s))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers_match_steer() {
        assert!(!valid_token(""));
        assert!(!valid_token(&"a".repeat(65)));
        assert!(valid_token("X-Request_Id.2~"));
        assert!(!valid_token("bad header"));
        assert!(check_hostname(&"a".repeat(64)).is_err());
        assert!(check_hostname("a..b").is_err());
        assert!(check_hostname("ok-1.b2").is_ok());
        assert!(check_hostname(&format!("{}.a", "a.".repeat(126))).is_err());
        assert!(check_listen("localhost:0").is_ok());
        assert!(check_listen("[::1]:80").is_ok());
        assert!(check_listen("[fe80::1%eth0]:80").is_ok());
        assert!(check_listen("example.com:80").is_err());
        assert!(parse_trusted_prefix("fe80::1%eth0").is_err());
        assert!(valid_name("a.b_c-D9"));
        assert!(!valid_name(""));
        assert!(!valid_name(&"a".repeat(65)));
    }

    #[test]
    fn ports_are_canonical_decimal() {
        for ok in ["1", "80", "65535"] {
            assert!(check_port(ok, false).is_ok(), "{ok}");
        }
        assert!(check_port("0", true).is_ok());
        for bad in [
            "0",
            "",
            "01",
            "+80",
            "-1",
            "-0",
            "65536",
            "99999999999",
            "8a",
            " 80",
        ] {
            assert!(check_port(bad, false).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn trusted_proxies_like_go() {
        let p = parse_trusted_prefix("192.168.1.7").unwrap();
        assert_eq!(p.to_string(), "192.168.1.7/32");
        assert_eq!(
            parse_trusted_prefix("::1.2.3.4").unwrap().to_string(),
            "::102:304/128"
        );
        assert_eq!(
            parse_trusted_prefix("::ffff:1.2.3.0/120")
                .unwrap()
                .to_string(),
            "::ffff:1.2.3.0/120"
        );
        let err = parse_trusted_prefix("10.0.0.1/8").unwrap_err();
        assert!(err.contains("did you mean 10.0.0.0/8?"), "{err}");
        assert!(
            parse_trusted_prefix("nope")
                .unwrap_err()
                .contains("not an IP address")
        );
    }

    #[test]
    fn policies_name_only_secure_tls12_suites() {
        for &id in MODERN.iter().chain(COMPATIBLE) {
            let s = suite_by_id(id);
            assert!(SECURE_SUITES.contains(&(s, false)), "{}", s.name);
        }
        assert!(
            MODERN
                .iter()
                .all(|&id| !suite_by_id(id).name.contains("CBC"))
        );
    }
}
