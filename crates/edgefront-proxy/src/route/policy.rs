//! Per-route policy: timeout and retry overrides, header edits and host
//! rewrite, as Envoy's route-level `timeout`, `retry_policy`,
//! `request_headers_to_add` / `_remove` and `host_rewrite_*` settings.
//!
//! A cluster carries the defaults for every route that sends to it: its
//! `timeout` for the whole exchange and its `retry` settings. A
//! [`RoutePolicy`] names only what one route does differently, and
//! [`RoutePolicy::resolve`] lays it over the cluster's config to give the
//! [`Effective`] settings the request path uses:
//!
//! - **Timeout.** `None` keeps the cluster's; `Some(d)` replaces it, and
//!   `Some(Duration::ZERO)` means no limit, as a zero cluster timeout does.
//! - **Retries.** Each field of a [`RetryOverride`] replaces the cluster's
//!   value and the rest are kept. A route on a cluster without retries can
//!   turn them on: the fields it leaves out take the config defaults that a
//!   cluster's `retry` block would have taken. `max_retries: Some(0)` turns
//!   retries off for the route. The retry *budget* stays the cluster's,
//!   shared by all its routes, since it guards the cluster's endpoints
//!   whichever route the load came through.
//! - **Headers.** Request and response [`HeaderEdits`] remove names first
//!   and then add values, as Envoy evaluates them, each addition with a
//!   [`HeaderAction`] (Envoy's `append_action`). Hop-by-hop headers,
//!   `Host` (rewritten with [`HostRewrite`] instead) and `Content-Length`
//!   are refused, so a route can neither break the message framing nor
//!   smuggle a second meaning past the next hop.
//! - **Host.** [`HostRewrite`] replaces the `Host` sent upstream with a
//!   fixed authority, a request header's value or the chosen endpoint's
//!   address. It runs before the request header edits, so a route can read
//!   a header such as `x-upstream-host` and then remove it. The client's
//!   own host is not lost: the forwarding headers, set earlier, already
//!   carry it in `X-Forwarded-Host`.
//!
//! The overrides are checked against the same limits config validation
//! applies to a cluster, against the cluster they resolve over, so a
//! resolved policy is always one a cluster could have been given directly.

use std::fmt;
use std::time::Duration;

use edgefront_core::config::{self, limits};
use http::header::{self, HeaderMap, HeaderName, HeaderValue};
use http::uri::Authority;

use crate::retry;

/// The longest route timeout, an hour, the cluster timeout's limit.
pub const MAX_TIMEOUT: Duration = limits::MAX_ROUTE_TIMEOUT;

/// The longest per-try timeout, an hour.
pub const MAX_PER_TRY_TIMEOUT: Duration = limits::MAX_PER_TRY_TIMEOUT;

/// The shortest and longest backoff, as for a cluster.
pub const BACKOFF_RANGE: (Duration, Duration) = (limits::MIN_BACKOFF, limits::MAX_BACKOFF);

/// The most edits in one [`HeaderEdits`], removals and additions together.
pub const MAX_HEADER_EDITS: usize = limits::MAX_HEADER_EDITS;

/// The headers no edit may name: the hop-by-hop ones, `Host` and
/// `Content-Length`. Config validation refuses the same ones.
const PROTECTED: [&str; 11] = limits::PROTECTED_HEADERS;

/// A route policy that cannot be used with its cluster, with the field it
/// is about, such as `retry.per_try_timeout`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyError {
    pub field: String,
    pub message: String,
}

impl PolicyError {
    fn new(field: impl Into<String>, message: impl Into<String>) -> PolicyError {
        PolicyError {
            field: field.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for PolicyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.field, self.message)
    }
}

impl std::error::Error for PolicyError {}

/// What one route does differently from its cluster. The default changes
/// nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RoutePolicy {
    /// The whole exchange's limit: `None` keeps the cluster's, zero means
    /// none.
    pub timeout: Option<Duration>,
    /// Retry fields that replace the cluster's.
    pub retry: Option<RetryOverride>,
    /// Edits to the request sent upstream.
    pub request_headers: HeaderEdits,
    /// Edits to the response sent to the client.
    pub response_headers: HeaderEdits,
    /// What the `Host` sent upstream becomes.
    pub host_rewrite: Option<HostRewrite>,
}

/// Retry fields a route replaces; `None` keeps the cluster's value, or the
/// config default when the cluster has no retries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RetryOverride {
    /// Zero turns retries off for the route.
    pub max_retries: Option<u32>,
    /// The `5xx` statuses retried, replacing the cluster's whole list.
    pub retry_on: Option<Vec<u16>>,
    /// Time to response headers per attempt; zero means none.
    pub per_try_timeout: Option<Duration>,
    pub backoff_base: Option<Duration>,
    pub backoff_max: Option<Duration>,
    pub max_body_bytes: Option<u64>,
}

/// How an added header meets values already there, as Envoy's
/// `HeaderValueOption.append_action`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum HeaderAction {
    /// Add the value after any already there.
    #[default]
    Append,
    /// Replace every value already there, or add it.
    Overwrite,
    /// Add it only when the header is absent.
    AddIfAbsent,
    /// Replace the values only when the header is present.
    OverwriteIfPresent,
}

/// One header added by a route.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderAdd {
    pub name: HeaderName,
    pub value: HeaderValue,
    pub action: HeaderAction,
}

/// Headers removed and then added, in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HeaderEdits {
    pub remove: Vec<HeaderName>,
    pub add: Vec<HeaderAdd>,
}

impl HeaderEdits {
    /// The edits a validated route's config names, under `field`.
    pub fn from_config(e: &config::HeaderEdits, field: &str) -> Result<HeaderEdits, PolicyError> {
        let name = |n: &str, at: String| {
            HeaderName::from_bytes(n.as_bytes())
                .map_err(|_| PolicyError::new(at, "not a header name"))
        };
        let mut out = HeaderEdits::default();
        for (i, n) in e.remove.iter().enumerate() {
            out.remove.push(name(n, format!("{field}.remove[{i}]"))?);
        }
        for (i, a) in e.add.iter().enumerate() {
            out.add.push(HeaderAdd {
                name: name(&a.name, format!("{field}.add[{i}].name"))?,
                value: HeaderValue::from_str(&a.value).map_err(|_| {
                    PolicyError::new(format!("{field}.add[{i}].value"), "not a header value")
                })?,
                action: match a.action {
                    config::HeaderAction::Append => HeaderAction::Append,
                    config::HeaderAction::Overwrite => HeaderAction::Overwrite,
                    config::HeaderAction::AddIfAbsent => HeaderAction::AddIfAbsent,
                    config::HeaderAction::OverwriteIfPresent => HeaderAction::OverwriteIfPresent,
                },
            });
        }
        out.validate(field)?;
        Ok(out)
    }

    /// Whether the edits change nothing.
    pub fn is_empty(&self) -> bool {
        self.remove.is_empty() && self.add.is_empty()
    }

    /// The edits, or the first that names a header a route may not touch.
    /// `field` prefixes the error's field, as `request_headers`.
    pub fn validate(&self, field: &str) -> Result<(), PolicyError> {
        if self.remove.len() + self.add.len() > MAX_HEADER_EDITS {
            return Err(PolicyError::new(
                field,
                format!("more than {MAX_HEADER_EDITS} edits"),
            ));
        }
        let removes = self.remove.iter().map(|n| ("remove", n));
        let adds = self.add.iter().map(|a| ("add", &a.name));
        for (i, (kind, name)) in removes.chain(adds).enumerate() {
            let at = if kind == "remove" {
                i
            } else {
                i - self.remove.len()
            };
            if PROTECTED.contains(&name.as_str()) {
                return Err(PolicyError::new(
                    format!("{field}.{kind}[{at}]"),
                    format!("{name} cannot be edited by a route"),
                ));
            }
        }
        Ok(())
    }

    /// Removes, then adds, as Envoy evaluates a route's header options.
    pub fn apply(&self, headers: &mut HeaderMap) {
        for name in &self.remove {
            headers.remove(name);
        }
        for add in &self.add {
            match add.action {
                HeaderAction::Append => {
                    headers.append(add.name.clone(), add.value.clone());
                }
                HeaderAction::Overwrite => {
                    headers.insert(add.name.clone(), add.value.clone());
                }
                HeaderAction::AddIfAbsent => {
                    if !headers.contains_key(&add.name) {
                        headers.insert(add.name.clone(), add.value.clone());
                    }
                }
                HeaderAction::OverwriteIfPresent => {
                    if headers.contains_key(&add.name) {
                        headers.insert(add.name.clone(), add.value.clone());
                    }
                }
            }
        }
    }
}

/// What the `Host` sent upstream becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostRewrite {
    /// A fixed authority, as Envoy's `host_rewrite_literal`.
    Literal(Authority),
    /// The value of a request header, when the request carries exactly one
    /// that is a valid authority; otherwise `Host` is left alone, as
    /// Envoy's `host_rewrite_header`.
    Header(HeaderName),
    /// The address of the endpoint the request is sent to, as Envoy's
    /// `auto_host_rewrite`.
    Endpoint,
}

impl HostRewrite {
    /// Sets `Host` in `headers` for a request about to go to `endpoint`
    /// (its `host:port`), and says whether it changed it.
    pub fn apply(&self, headers: &mut HeaderMap, endpoint: &str) -> bool {
        let value = match self {
            HostRewrite::Literal(authority) => HeaderValue::from_str(authority.as_str()).ok(),
            HostRewrite::Header(name) => {
                let mut values = headers.get_all(name).iter();
                match (values.next(), values.next()) {
                    (Some(v), None) if is_authority(v.as_bytes()) => Some(v.clone()),
                    _ => None,
                }
            }
            HostRewrite::Endpoint => HeaderValue::from_str(endpoint)
                .ok()
                .filter(|v| is_authority(v.as_bytes())),
        };
        match value {
            Some(v) => {
                headers.insert(header::HOST, v);
                true
            }
            None => false,
        }
    }
}

/// Whether `v` is a bare authority (`host` or `host:port`) with no user
/// info, so it can stand as a `Host` header.
fn is_authority(v: &[u8]) -> bool {
    !v.is_empty() && !v.contains(&b'@') && Authority::try_from(v).is_ok()
}

/// A cluster's settings with a route's overrides laid over them.
#[derive(Debug, Clone, PartialEq)]
pub struct Effective {
    /// The whole exchange's limit, `None` for none.
    pub timeout: Option<Duration>,
    /// The retry settings, `None` when the route makes no retries. Their
    /// `budget` is the cluster's.
    pub retry: Option<config::Retry>,
}

impl Effective {
    /// The retry decisions for the request path, when there are retries.
    pub fn retry_policy(&self) -> Option<retry::Policy> {
        self.retry.as_ref().map(retry::Policy::new)
    }

    /// The per-try timeout, when retries are on and it is limited.
    pub fn per_try_timeout(&self) -> Option<Duration> {
        self.retry
            .as_ref()
            .map(|r| r.per_try_timeout)
            .filter(|d| !d.is_zero())
    }
}

/// The retry block a cluster gets when its config names `retry` with no
/// fields: what a route turning retries on starts from.
pub fn default_retry() -> config::Retry {
    config::Retry::defaults()
}

impl RoutePolicy {
    /// The policy a validated route's config gives: its `timeout`,
    /// `retry`, `request_headers`, `response_headers` and `host_rewrite`.
    /// A name or value config validation would have refused is an error
    /// naming its field.
    pub fn from_config(r: &config::Route) -> Result<RoutePolicy, PolicyError> {
        Ok(RoutePolicy {
            timeout: r.timeout,
            retry: r.retry.as_ref().map(|o| RetryOverride {
                max_retries: o.max_retries,
                retry_on: o.retry_on.clone(),
                per_try_timeout: o.per_try_timeout,
                backoff_base: o.backoff_base,
                backoff_max: o.backoff_max,
                max_body_bytes: o.max_body_bytes,
            }),
            request_headers: HeaderEdits::from_config(&r.request_headers, "request_headers")?,
            response_headers: HeaderEdits::from_config(&r.response_headers, "response_headers")?,
            host_rewrite: match &r.host_rewrite {
                None => None,
                Some(config::HostRewrite::Literal(a)) => Some(HostRewrite::Literal(
                    Authority::try_from(a.as_str())
                        .ok()
                        .filter(|_| !a.contains('@'))
                        .ok_or_else(|| {
                            PolicyError::new("host_rewrite.literal", "not a host or host:port")
                        })?,
                )),
                Some(config::HostRewrite::Header(h)) => Some(HostRewrite::Header(
                    HeaderName::from_bytes(h.as_bytes()).map_err(|_| {
                        PolicyError::new("host_rewrite.header", "not a header name")
                    })?,
                )),
                Some(config::HostRewrite::Endpoint) => Some(HostRewrite::Endpoint),
            },
        })
    }

    /// Whether the policy changes nothing, so the cluster's settings hold.
    pub fn is_empty(&self) -> bool {
        *self == RoutePolicy::default()
    }

    /// The cluster's settings with this route's overrides, or the first
    /// override that is out of range for it.
    pub fn resolve(&self, cluster: &config::Cluster) -> Result<Effective, PolicyError> {
        self.request_headers.validate("request_headers")?;
        self.response_headers.validate("response_headers")?;
        if let Some(HostRewrite::Header(name)) = &self.host_rewrite
            && PROTECTED.contains(&name.as_str())
        {
            return Err(PolicyError::new(
                "host_rewrite.header",
                format!("{name} cannot name the new host"),
            ));
        }

        let timeout = match self.timeout {
            None => cluster.timeout,
            Some(t) if t > MAX_TIMEOUT => {
                return Err(PolicyError::new("timeout", "must be at most 1h"));
            }
            Some(t) => t,
        };
        let retry = match &self.retry {
            None => cluster.retry.clone(),
            Some(o) => resolve_retry(o, cluster.retry.as_ref())?,
        };
        if let Some(r) = &retry
            && !timeout.is_zero()
            && r.per_try_timeout > timeout
        {
            return Err(PolicyError::new(
                "retry.per_try_timeout",
                "must not exceed the route's timeout",
            ));
        }
        Ok(Effective {
            timeout: Some(timeout).filter(|t| !t.is_zero()),
            retry,
        })
    }

    /// Whether the `Host` sent upstream is the endpoint's address, which
    /// only the attempt knows: [`RoutePolicy::prepare_request`] leaves it
    /// to [`HostRewrite::apply`] on each attempt.
    pub fn rewrites_to_endpoint(&self) -> bool {
        self.host_rewrite == Some(HostRewrite::Endpoint)
    }

    /// Prepares a request before an endpoint is picked: a literal or
    /// header host rewrite, then the request header edits. An endpoint
    /// rewrite is left for each attempt; since no edit may touch `Host`,
    /// the result is what [`RoutePolicy::apply_request`] gives. Call it
    /// after the forwarding headers are set.
    pub fn prepare_request(&self, headers: &mut HeaderMap) {
        match &self.host_rewrite {
            Some(HostRewrite::Endpoint) | None => {}
            Some(rewrite) => {
                rewrite.apply(headers, "");
            }
        }
        self.request_headers.apply(headers);
    }

    /// Prepares a request going to `endpoint`: the host rewrite, then the
    /// request header edits. Call it after the forwarding headers are set,
    /// so `X-Forwarded-Host` keeps the client's host.
    pub fn apply_request(&self, headers: &mut HeaderMap, endpoint: &str) {
        if let Some(rewrite) = &self.host_rewrite {
            rewrite.apply(headers, endpoint);
        }
        self.request_headers.apply(headers);
    }

    /// Edits a response on its way to the client.
    pub fn apply_response(&self, headers: &mut HeaderMap) {
        self.response_headers.apply(headers);
    }
}

/// `base` (the cluster's retries, or the defaults) with `o` laid over it,
/// `None` when it turns retries off.
fn resolve_retry(
    o: &RetryOverride,
    base: Option<&config::Retry>,
) -> Result<Option<config::Retry>, PolicyError> {
    let mut r = base.cloned().unwrap_or_else(default_retry);
    if let Some(n) = o.max_retries {
        if n > limits::MAX_RETRIES {
            return Err(PolicyError::new(
                "retry.max_retries",
                format!("must be between 0 and {}", limits::MAX_RETRIES),
            ));
        }
        r.max_retries = n;
    }
    if let Some(statuses) = &o.retry_on {
        for (i, &s) in statuses.iter().enumerate() {
            if !(500..=599).contains(&s) {
                return Err(PolicyError::new(
                    format!("retry.retry_on[{i}]"),
                    "must be a 5xx status",
                ));
            }
            if statuses[..i].contains(&s) {
                return Err(PolicyError::new(
                    format!("retry.retry_on[{i}]"),
                    format!("duplicate status {s}"),
                ));
            }
        }
        r.retry_on = statuses.clone();
    }
    if let Some(d) = o.per_try_timeout {
        if d > MAX_PER_TRY_TIMEOUT {
            return Err(PolicyError::new(
                "retry.per_try_timeout",
                "must be at most 1h",
            ));
        }
        r.per_try_timeout = d;
    }
    let (min, max) = BACKOFF_RANGE;
    for (field, value) in [
        ("retry.backoff_base", o.backoff_base),
        ("retry.backoff_max", o.backoff_max),
    ] {
        if value.is_some_and(|d| d < min || d > max) {
            return Err(PolicyError::new(field, "must be between 1ms and 1m"));
        }
    }
    if let Some(d) = o.backoff_base {
        r.backoff_base = d;
        // As in config, a cap left unset is at least the base.
        if o.backoff_max.is_none() {
            r.backoff_max = r.backoff_max.max(d);
        }
    }
    if let Some(d) = o.backoff_max {
        r.backoff_max = d;
    }
    if r.backoff_max < r.backoff_base {
        return Err(PolicyError::new(
            "retry.backoff_max",
            "must not be less than backoff_base",
        ));
    }
    if let Some(n) = o.max_body_bytes {
        if n > limits::MAX_RETRY_BODY_BYTES {
            return Err(PolicyError::new(
                "retry.max_body_bytes",
                format!("must be between 0 and {}", limits::MAX_RETRY_BODY_BYTES),
            ));
        }
        r.max_body_bytes = n;
    }
    Ok((r.max_retries > 0).then_some(r))
}

#[cfg(test)]
mod tests {
    use super::*;
    use edgefront_core::config::{Config, defaults};

    const MS: Duration = Duration::from_millis(1);

    fn cluster(json: &str) -> config::Cluster {
        let text = format!(
            r#"{{"listen":"127.0.0.1:0","routes":[{{"host":"*","path_prefix":"/","cluster":"c"}}],
                "clusters":[{{"name":"c","endpoints":[{{"address":"127.0.0.1:9000"}}]{json}}}]}}"#
        );
        let cfg = Config::from_json(text.as_bytes()).expect("valid config");
        cfg.clusters.into_iter().next().unwrap()
    }

    fn name(s: &'static str) -> HeaderName {
        HeaderName::from_static(s)
    }

    fn value(s: &'static str) -> HeaderValue {
        HeaderValue::from_static(s)
    }

    fn values(h: &HeaderMap, n: &str) -> Vec<String> {
        h.get_all(n)
            .iter()
            .map(|v| v.to_str().unwrap().to_owned())
            .collect()
    }

    #[test]
    fn an_empty_policy_keeps_the_cluster_settings() {
        let c = cluster(r#","timeout":"3s","retry":{"max_retries":3,"retry_on":[503]}"#);
        let e = RoutePolicy::default().resolve(&c).unwrap();
        assert!(RoutePolicy::default().is_empty());
        assert_eq!(e.timeout, Some(Duration::from_secs(3)));
        assert_eq!(e.retry, c.retry);
        assert_eq!(e.retry_policy(), c.retry.as_ref().map(retry::Policy::new));

        let plain = cluster("");
        let e = RoutePolicy::default().resolve(&plain).unwrap();
        assert_eq!(e.timeout, Some(defaults::TIMEOUT));
        assert_eq!(e.retry, None);
        assert_eq!(e.retry_policy(), None);
        assert_eq!(e.per_try_timeout(), None);
    }

    /// Each row: the cluster's JSON, the route's policy, and the timeout,
    /// max retries, retried statuses, per-try timeout and body cap that
    /// must come out.
    #[test]
    fn route_policy_overrides_cluster_defaults() {
        type Row = (
            &'static str,
            RoutePolicy,
            Option<Duration>,
            Option<(u32, Vec<u16>, Duration, u64)>,
        );
        let base = r#","timeout":"10s","retry":{"max_retries":2,"retry_on":[502,503],"per_try_timeout":"2s","max_body_bytes":1024}"#;
        let rows: Vec<Row> = vec![
            // The route's timeout replaces the cluster's.
            (
                base,
                RoutePolicy {
                    timeout: Some(Duration::from_secs(4)),
                    ..Default::default()
                },
                Some(Duration::from_secs(4)),
                Some((2, vec![502, 503], Duration::from_secs(2), 1024)),
            ),
            // Zero lifts the limit.
            (
                base,
                RoutePolicy {
                    timeout: Some(Duration::ZERO),
                    ..Default::default()
                },
                None,
                Some((2, vec![502, 503], Duration::from_secs(2), 1024)),
            ),
            // One retry field changes; the others stay the cluster's.
            (
                base,
                RoutePolicy {
                    retry: Some(RetryOverride {
                        max_retries: Some(5),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                Some(Duration::from_secs(10)),
                Some((5, vec![502, 503], Duration::from_secs(2), 1024)),
            ),
            (
                base,
                RoutePolicy {
                    retry: Some(RetryOverride {
                        retry_on: Some(vec![500]),
                        per_try_timeout: Some(Duration::from_millis(300)),
                        max_body_bytes: Some(0),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                Some(Duration::from_secs(10)),
                Some((2, vec![500], Duration::from_millis(300), 0)),
            ),
            // Zero retries turns them off for the route alone.
            (
                base,
                RoutePolicy {
                    retry: Some(RetryOverride {
                        max_retries: Some(0),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                Some(Duration::from_secs(10)),
                None,
            ),
            // A cluster without retries: the route turns them on, and what
            // it leaves out takes the config defaults.
            (
                r#","timeout":"1s""#,
                RoutePolicy {
                    retry: Some(RetryOverride {
                        max_retries: Some(1),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                Some(Duration::from_secs(1)),
                Some((
                    1,
                    defaults::RETRY_ON.to_vec(),
                    Duration::ZERO,
                    defaults::RETRY_BODY_BYTES,
                )),
            ),
            // An empty override on such a cluster is the default block.
            (
                "",
                RoutePolicy {
                    retry: Some(RetryOverride::default()),
                    ..Default::default()
                },
                Some(defaults::TIMEOUT),
                Some((
                    defaults::MAX_RETRIES,
                    defaults::RETRY_ON.to_vec(),
                    Duration::ZERO,
                    defaults::RETRY_BODY_BYTES,
                )),
            ),
        ];
        for (i, (json, policy, timeout, retry)) in rows.into_iter().enumerate() {
            let c = cluster(json);
            let e = policy
                .resolve(&c)
                .unwrap_or_else(|e| panic!("row {i}: {e}"));
            assert_eq!(e.timeout, timeout, "row {i} timeout");
            let got = e.retry.as_ref().map(|r| {
                (
                    r.max_retries,
                    r.retry_on.clone(),
                    r.per_try_timeout,
                    r.max_body_bytes,
                )
            });
            assert_eq!(got, retry, "row {i} retry");
            // The budget is always the cluster's (or the default).
            if let Some(r) = &e.retry {
                let want = c
                    .retry
                    .as_ref()
                    .map_or(default_retry().budget, |r| r.budget.clone());
                assert_eq!(r.budget, want, "row {i} budget");
            }
        }
    }

    #[test]
    fn the_resolved_retry_policy_decides_with_the_route_values() {
        let c = cluster(r#","retry":{"max_retries":1,"retry_on":[503]}"#);
        let cluster_policy = RoutePolicy::default()
            .resolve(&c)
            .unwrap()
            .retry_policy()
            .unwrap();
        assert!(cluster_policy.retryable(0, true, true, retry::Outcome::Http5xx(503)));
        assert!(!cluster_policy.retryable(0, true, true, retry::Outcome::Http5xx(500)));
        assert!(!cluster_policy.retryable(1, true, true, retry::Outcome::Http5xx(503)));

        let route = RoutePolicy {
            retry: Some(RetryOverride {
                max_retries: Some(3),
                retry_on: Some(vec![500]),
                per_try_timeout: Some(Duration::from_millis(250)),
                ..Default::default()
            }),
            ..Default::default()
        };
        let e = route.resolve(&c).unwrap();
        let p = e.retry_policy().unwrap();
        assert!(p.retryable(2, true, true, retry::Outcome::Http5xx(500)));
        assert!(!p.retryable(0, true, true, retry::Outcome::Http5xx(503)));
        assert!(!p.retryable(3, true, true, retry::Outcome::Http5xx(500)));
        assert_eq!(p.per_try_timeout(), Some(Duration::from_millis(250)));
        assert_eq!(e.per_try_timeout(), Some(Duration::from_millis(250)));
    }

    #[test]
    fn backoff_overrides_keep_the_cap_at_least_the_base() {
        let c = cluster(r#","retry":{"backoff_base":"10ms","backoff_max":"40ms"}"#);
        let only_base = RoutePolicy {
            retry: Some(RetryOverride {
                backoff_base: Some(100 * MS),
                ..Default::default()
            }),
            ..Default::default()
        };
        let r = only_base.resolve(&c).unwrap().retry.unwrap();
        assert_eq!((r.backoff_base, r.backoff_max), (100 * MS, 100 * MS));

        let both = RoutePolicy {
            retry: Some(RetryOverride {
                backoff_base: Some(5 * MS),
                backoff_max: Some(500 * MS),
                ..Default::default()
            }),
            ..Default::default()
        };
        let r = both.resolve(&c).unwrap().retry.unwrap();
        assert_eq!((r.backoff_base, r.backoff_max), (5 * MS, 500 * MS));

        let only_max = RoutePolicy {
            retry: Some(RetryOverride {
                backoff_max: Some(5 * MS),
                ..Default::default()
            }),
            ..Default::default()
        };
        let e = only_max.resolve(&c).unwrap_err();
        assert_eq!(e.field, "retry.backoff_max");
    }

    #[test]
    fn out_of_range_overrides_are_refused_with_their_field() {
        let c = cluster(r#","timeout":"2s","retry":{"per_try_timeout":"1s"}"#);
        let retry = |o: RetryOverride| RoutePolicy {
            retry: Some(o),
            ..Default::default()
        };
        let cases: Vec<(RoutePolicy, &str)> = vec![
            (
                RoutePolicy {
                    timeout: Some(MAX_TIMEOUT + MS),
                    ..Default::default()
                },
                "timeout",
            ),
            // The cluster's per-try timeout is over the route's timeout.
            (
                RoutePolicy {
                    timeout: Some(500 * MS),
                    ..Default::default()
                },
                "retry.per_try_timeout",
            ),
            (
                retry(RetryOverride {
                    per_try_timeout: Some(Duration::from_secs(3)),
                    ..Default::default()
                }),
                "retry.per_try_timeout",
            ),
            (
                retry(RetryOverride {
                    per_try_timeout: Some(MAX_PER_TRY_TIMEOUT + MS),
                    ..Default::default()
                }),
                "retry.per_try_timeout",
            ),
            (
                retry(RetryOverride {
                    max_retries: Some(limits::MAX_RETRIES + 1),
                    ..Default::default()
                }),
                "retry.max_retries",
            ),
            (
                retry(RetryOverride {
                    retry_on: Some(vec![503, 404]),
                    ..Default::default()
                }),
                "retry.retry_on[1]",
            ),
            (
                retry(RetryOverride {
                    retry_on: Some(vec![503, 502, 503]),
                    ..Default::default()
                }),
                "retry.retry_on[2]",
            ),
            (
                retry(RetryOverride {
                    backoff_base: Some(Duration::ZERO),
                    ..Default::default()
                }),
                "retry.backoff_base",
            ),
            (
                retry(RetryOverride {
                    backoff_max: Some(Duration::from_secs(61)),
                    ..Default::default()
                }),
                "retry.backoff_max",
            ),
            (
                retry(RetryOverride {
                    max_body_bytes: Some(limits::MAX_RETRY_BODY_BYTES + 1),
                    ..Default::default()
                }),
                "retry.max_body_bytes",
            ),
            (
                RoutePolicy {
                    request_headers: HeaderEdits {
                        remove: vec![name("x-a"), name("connection")],
                        add: vec![],
                    },
                    ..Default::default()
                },
                "request_headers.remove[1]",
            ),
            (
                RoutePolicy {
                    response_headers: HeaderEdits {
                        remove: vec![name("x-a")],
                        add: vec![HeaderAdd {
                            name: name("content-length"),
                            value: value("1"),
                            action: HeaderAction::Overwrite,
                        }],
                    },
                    ..Default::default()
                },
                "response_headers.add[0]",
            ),
            (
                RoutePolicy {
                    request_headers: HeaderEdits {
                        remove: vec![],
                        add: vec![HeaderAdd {
                            name: name("host"),
                            value: value("a"),
                            action: HeaderAction::Overwrite,
                        }],
                    },
                    ..Default::default()
                },
                "request_headers.add[0]",
            ),
            (
                RoutePolicy {
                    request_headers: HeaderEdits {
                        remove: vec![name("x-a"); MAX_HEADER_EDITS + 1],
                        add: vec![],
                    },
                    ..Default::default()
                },
                "request_headers",
            ),
            (
                RoutePolicy {
                    host_rewrite: Some(HostRewrite::Header(name("transfer-encoding"))),
                    ..Default::default()
                },
                "host_rewrite.header",
            ),
        ];
        for (policy, field) in cases {
            let e = policy.resolve(&c).expect_err(field);
            assert_eq!(e.field, field, "{e}");
            assert!(!e.to_string().is_empty());
        }

        // Inside the limits, the same shapes resolve.
        let ok = RoutePolicy {
            timeout: Some(Duration::from_secs(1)),
            retry: Some(RetryOverride {
                max_retries: Some(limits::MAX_RETRIES),
                retry_on: Some(vec![500, 599]),
                max_body_bytes: Some(limits::MAX_RETRY_BODY_BYTES),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(ok.resolve(&c).is_ok());
        // With no route timeout limit, any per-try timeout up to an hour.
        let unlimited = RoutePolicy {
            timeout: Some(Duration::ZERO),
            retry: Some(RetryOverride {
                per_try_timeout: Some(MAX_PER_TRY_TIMEOUT),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(unlimited.resolve(&c).is_ok());
    }

    /// Each row: the request's headers, one addition, and the values of
    /// `x-a` after it.
    #[test]
    fn header_actions_table() {
        use HeaderAction::*;
        let rows: [(&[&str], HeaderAction, &[&str]); 8] = [
            (&[], Append, &["new"]),
            (&["old"], Append, &["old", "new"]),
            (&[], Overwrite, &["new"]),
            (&["old", "older"], Overwrite, &["new"]),
            (&[], AddIfAbsent, &["new"]),
            (&["old"], AddIfAbsent, &["old"]),
            (&[], OverwriteIfPresent, &[]),
            (&["old", "older"], OverwriteIfPresent, &["new"]),
        ];
        for (before, action, after) in rows {
            let mut h = HeaderMap::new();
            for v in before {
                h.append("x-a", HeaderValue::from_str(v).unwrap());
            }
            h.insert("x-other", value("kept"));
            let edits = HeaderEdits {
                remove: vec![],
                add: vec![HeaderAdd {
                    name: name("x-a"),
                    value: value("new"),
                    action,
                }],
            };
            edits.apply(&mut h);
            assert_eq!(values(&h, "x-a"), after, "{before:?} {action:?}");
            assert_eq!(values(&h, "x-other"), ["kept"]);
        }
    }

    #[test]
    fn removals_run_before_additions() {
        let mut h = HeaderMap::new();
        h.append("x-a", value("1"));
        h.append("x-a", value("2"));
        h.insert("x-secret", value("s"));
        h.insert("x-keep", value("k"));
        let edits = HeaderEdits {
            remove: vec![name("x-a"), name("x-secret"), name("x-absent")],
            add: vec![
                HeaderAdd {
                    name: name("x-a"),
                    value: value("route"),
                    action: HeaderAction::Append,
                },
                // Absent again after the removal, so it is added.
                HeaderAdd {
                    name: name("x-secret"),
                    value: value("new"),
                    action: HeaderAction::AddIfAbsent,
                },
                HeaderAdd {
                    name: name("x-a"),
                    value: value("second"),
                    action: HeaderAction::Append,
                },
            ],
        };
        assert!(!edits.is_empty());
        assert!(HeaderEdits::default().is_empty());
        edits.apply(&mut h);
        assert_eq!(values(&h, "x-a"), ["route", "second"]);
        assert_eq!(values(&h, "x-secret"), ["new"]);
        assert_eq!(values(&h, "x-keep"), ["k"]);
    }

    #[test]
    fn host_rewrites() {
        let start = || {
            let mut h = HeaderMap::new();
            h.insert(header::HOST, value("client.example"));
            h
        };
        let host = |h: &HeaderMap| h[header::HOST].to_str().unwrap().to_owned();

        let mut h = start();
        let lit = HostRewrite::Literal(Authority::from_static("origin.internal:8443"));
        assert!(lit.apply(&mut h, "10.0.0.1:80"));
        assert_eq!(host(&h), "origin.internal:8443");

        let mut h = start();
        assert!(HostRewrite::Endpoint.apply(&mut h, "10.0.0.1:8080"));
        assert_eq!(host(&h), "10.0.0.1:8080");
        let mut h = start();
        assert!(HostRewrite::Endpoint.apply(&mut h, "[::1]:8080"));
        assert_eq!(host(&h), "[::1]:8080");
        let mut h = start();
        assert!(!HostRewrite::Endpoint.apply(&mut h, "bad host"));
        assert_eq!(host(&h), "client.example");

        let by_header = HostRewrite::Header(name("x-upstream-host"));
        // Each row: the header's values and the host that results.
        let rows: [(&[&str], &str); 6] = [
            (&["api.internal"], "api.internal"),
            (&["api.internal:81"], "api.internal:81"),
            (&[], "client.example"),
            (&["a.internal", "b.internal"], "client.example"),
            (&["user@evil.example"], "client.example"),
            (&["a/b"], "client.example"),
        ];
        for (vals, want) in rows {
            let mut h = start();
            for v in vals {
                h.append("x-upstream-host", HeaderValue::from_str(v).unwrap());
            }
            let changed = by_header.apply(&mut h, "10.0.0.1:80");
            assert_eq!(host(&h), want, "{vals:?}");
            assert_eq!(changed, want != "client.example");
        }
        let mut h = start();
        h.insert("x-upstream-host", value(""));
        assert!(!by_header.apply(&mut h, "10.0.0.1:80"));
    }

    #[test]
    fn a_request_header_can_name_the_host_and_then_be_removed() {
        let policy = RoutePolicy {
            host_rewrite: Some(HostRewrite::Header(name("x-upstream-host"))),
            request_headers: HeaderEdits {
                remove: vec![name("x-upstream-host")],
                add: vec![HeaderAdd {
                    name: name("x-route"),
                    value: value("api"),
                    action: HeaderAction::Overwrite,
                }],
            },
            response_headers: HeaderEdits {
                remove: vec![name("server")],
                add: vec![HeaderAdd {
                    name: name("cache-control"),
                    value: value("no-store"),
                    action: HeaderAction::AddIfAbsent,
                }],
            },
            ..Default::default()
        };
        assert!(!policy.is_empty());
        let c = cluster("");
        assert!(policy.resolve(&c).is_ok());

        let mut req = HeaderMap::new();
        req.insert(header::HOST, value("client.example"));
        req.insert("x-upstream-host", value("blue.internal"));
        req.insert("x-route", value("spoofed"));
        policy.apply_request(&mut req, "10.0.0.1:80");
        assert_eq!(values(&req, "host"), ["blue.internal"]);
        assert!(!req.contains_key("x-upstream-host"));
        assert_eq!(values(&req, "x-route"), ["api"]);

        let mut resp = HeaderMap::new();
        resp.insert("server", value("origin/1.0"));
        resp.insert("cache-control", value("max-age=60"));
        policy.apply_response(&mut resp);
        assert!(!resp.contains_key("server"));
        assert_eq!(values(&resp, "cache-control"), ["max-age=60"]);
        let mut resp = HeaderMap::new();
        policy.apply_response(&mut resp);
        assert_eq!(values(&resp, "cache-control"), ["no-store"]);

        // Without a rewrite the client's host goes through.
        let mut req = HeaderMap::new();
        req.insert(header::HOST, value("client.example"));
        RoutePolicy::default().apply_request(&mut req, "10.0.0.1:80");
        assert_eq!(values(&req, "host"), ["client.example"]);
    }

    #[test]
    fn default_retry_matches_an_empty_cluster_retry_block() {
        let c = cluster(r#","retry":{}"#);
        assert_eq!(c.retry, Some(default_retry()));
    }

    /// A route's config becomes the policy it names, field for field.
    #[test]
    fn from_config_carries_every_field() {
        let text = r#"{"listen":"127.0.0.1:0","clusters":[{"name":"c","endpoints":[{"address":"127.0.0.1:9000"}]}],
            "routes":[
              {"path_prefix":"/a","cluster":"c","timeout":"2s",
               "retry":{"max_retries":1,"retry_on":[503],"per_try_timeout":"1s","backoff_base":"5ms","backoff_max":"9ms","max_body_bytes":10},
               "request_headers":{"remove":["X-Secret"],"add":[{"name":"x-r","value":"1","action":"overwrite"}]},
               "response_headers":{"add":[{"name":"x-s","value":"2","action":"add_if_absent"},{"name":"x-t","value":"3","action":"overwrite_if_present"},{"name":"x-u","value":"4"}]},
               "host_rewrite":{"literal":"api.internal:81"}},
              {"path_prefix":"/b","cluster":"c","host_rewrite":{"header":"X-Up"}},
              {"path_prefix":"/c","cluster":"c","host_rewrite":{"endpoint":true}},
              {"cluster":"c"}]}"#;
        let cfg = Config::from_json(text.as_bytes()).unwrap();
        let p = RoutePolicy::from_config(&cfg.routes[0]).unwrap();
        assert_eq!(p.timeout, Some(Duration::from_secs(2)));
        assert_eq!(
            p.retry,
            Some(RetryOverride {
                max_retries: Some(1),
                retry_on: Some(vec![503]),
                per_try_timeout: Some(Duration::from_secs(1)),
                backoff_base: Some(5 * MS),
                backoff_max: Some(9 * MS),
                max_body_bytes: Some(10),
            })
        );
        assert_eq!(p.request_headers.remove, [name("x-secret")]);
        assert_eq!(
            p.request_headers.add,
            [HeaderAdd {
                name: name("x-r"),
                value: value("1"),
                action: HeaderAction::Overwrite
            }]
        );
        let actions: Vec<_> = p.response_headers.add.iter().map(|a| a.action).collect();
        assert_eq!(
            actions,
            [
                HeaderAction::AddIfAbsent,
                HeaderAction::OverwriteIfPresent,
                HeaderAction::Append
            ]
        );
        assert_eq!(
            p.host_rewrite,
            Some(HostRewrite::Literal(Authority::from_static(
                "api.internal:81"
            )))
        );
        assert!(!p.rewrites_to_endpoint());
        let p = RoutePolicy::from_config(&cfg.routes[1]).unwrap();
        assert_eq!(p.host_rewrite, Some(HostRewrite::Header(name("x-up"))));
        let p = RoutePolicy::from_config(&cfg.routes[2]).unwrap();
        assert!(p.rewrites_to_endpoint());
        assert!(RoutePolicy::from_config(&cfg.routes[3]).unwrap().is_empty());

        // A route built in code, unvalidated, is refused with its field.
        let mut bad = cfg.routes[3].clone();
        bad.host_rewrite = Some(config::HostRewrite::Literal("u@h".into()));
        let err = RoutePolicy::from_config(&bad).unwrap_err();
        assert_eq!(err.field, "host_rewrite.literal");
        bad.host_rewrite = Some(config::HostRewrite::Header("a b".into()));
        assert_eq!(
            RoutePolicy::from_config(&bad).unwrap_err().field,
            "host_rewrite.header"
        );
        bad.host_rewrite = None;
        bad.request_headers.remove = vec!["a b".into()];
        assert_eq!(
            RoutePolicy::from_config(&bad).unwrap_err().field,
            "request_headers.remove[0]"
        );
        bad.request_headers.remove = vec!["connection".into()];
        assert_eq!(
            RoutePolicy::from_config(&bad).unwrap_err().field,
            "request_headers.remove[0]"
        );
        bad.request_headers.remove.clear();
        bad.response_headers.add = vec![config::HeaderAdd {
            name: "x".into(),
            value: "a\nb".into(),
            action: config::HeaderAction::Append,
        }];
        assert_eq!(
            RoutePolicy::from_config(&bad).unwrap_err().field,
            "response_headers.add[0].value"
        );
        bad.response_headers.add[0].name = "a b".into();
        assert_eq!(
            RoutePolicy::from_config(&bad).unwrap_err().field,
            "response_headers.add[0].name"
        );
    }

    /// Prepared before the pick, a request is what `apply_request` makes
    /// of it, except an endpoint rewrite, which each attempt applies.
    #[test]
    fn prepare_request_leaves_only_the_endpoint_rewrite() {
        let edits = HeaderEdits {
            remove: vec![name("x-up")],
            add: vec![HeaderAdd {
                name: name("x-r"),
                value: value("1"),
                action: HeaderAction::Append,
            }],
        };
        for rewrite in [
            None,
            Some(HostRewrite::Literal(Authority::from_static("lit:1"))),
            Some(HostRewrite::Header(name("x-up"))),
            Some(HostRewrite::Endpoint),
        ] {
            let p = RoutePolicy {
                host_rewrite: rewrite.clone(),
                request_headers: edits.clone(),
                ..Default::default()
            };
            let mut base = HeaderMap::new();
            base.insert(header::HOST, value("client"));
            base.insert("x-up", value("up:2"));
            let mut whole = base.clone();
            p.apply_request(&mut whole, "10.0.0.9:80");
            let mut prepared = base.clone();
            p.prepare_request(&mut prepared);
            if p.rewrites_to_endpoint() {
                assert_eq!(values(&prepared, "host"), ["client"]);
                HostRewrite::Endpoint.apply(&mut prepared, "10.0.0.9:80");
            }
            assert_eq!(prepared, whole, "{rewrite:?}");
        }
    }

    use proptest::prelude::*;

    fn dur(max_ms: u64) -> impl Strategy<Value = Option<u64>> {
        prop::option::of(0..=max_ms)
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(512))]

        /// Config validation accepts a route's timeout and retries over its
        /// cluster exactly when `resolve` does, and then they agree on
        /// the retries in force.
        #[test]
        fn validation_agrees_with_resolve(
            cluster_timeout in 0u64..=3_000,
            cluster_retry in prop::option::of((0u32..=5, 0u64..=3_000, 1u64..=300, 1u64..=300)),
            route_timeout in dur(3_000),
            max_retries in prop::option::of(0u32..=5),
            per_try in dur(3_000),
            base in prop::option::of(1u64..=300),
            max in prop::option::of(1u64..=300),
            has_retry in any::<bool>(),
        ) {
            let cluster_retry = cluster_retry
                .filter(|&(_, per_try, _, _)| cluster_timeout == 0 || per_try <= cluster_timeout)
                .map(|(n, per_try, base, max)| (n, per_try, base, base.max(max)));
            let retry_json = cluster_retry.map_or(String::new(), |(n, p, b, m)| {
                format!(r#","retry":{{"max_retries":{n},"per_try_timeout":"{p}ms","backoff_base":"{b}ms","backoff_max":"{m}ms"}}"#)
            });
            let cluster_json = format!(r#","timeout":"{cluster_timeout}ms"{retry_json}"#);
            let c = cluster(&cluster_json);

            let ms_field = |k: &str, v: Option<u64>| v.map(|v| format!(r#""{k}":"{v}ms""#));
            let o = RetryOverride {
                max_retries,
                per_try_timeout: per_try.map(Duration::from_millis),
                backoff_base: base.map(Duration::from_millis),
                backoff_max: max.map(Duration::from_millis),
                ..Default::default()
            };
            let mut fields: Vec<String> = Vec::new();
            fields.extend(ms_field("timeout", route_timeout));
            if has_retry {
                let inner: Vec<String> = [
                    max_retries.map(|n| format!(r#""max_retries":{n}"#)),
                    ms_field("per_try_timeout", per_try),
                    ms_field("backoff_base", base),
                    ms_field("backoff_max", max),
                ]
                .into_iter()
                .flatten()
                .collect();
                fields.push(format!(r#""retry":{{{}}}"#, inner.join(",")));
            }
            let extra = fields.iter().map(|f| format!(",{f}")).collect::<String>();
            let text = format!(
                r#"{{"listen":"127.0.0.1:0","routes":[{{"host":"*","path_prefix":"/","cluster":"c"{extra}}}],
                    "clusters":[{{"name":"c","endpoints":[{{"address":"127.0.0.1:9000"}}]{cluster_json}}}]}}"#
            );
            let policy = RoutePolicy {
                timeout: route_timeout.map(Duration::from_millis),
                retry: has_retry.then_some(o),
                ..Default::default()
            };
            let resolved = policy.resolve(&c);
            match Config::from_json(text.as_bytes()) {
                Ok(cfg) => {
                    let e = resolved.map_err(|e| TestCaseError::fail(format!("{text}: {e}")))?;
                    let from = RoutePolicy::from_config(&cfg.routes[0]).unwrap();
                    prop_assert_eq!(&from, &policy);
                    let r = &cfg.routes[0];
                    let want = match &r.retry {
                        Some(o) => o.over(c.retry.as_ref()),
                        None => c.retry.clone(),
                    };
                    prop_assert_eq!(e.retry, want);
                }
                Err(err) => prop_assert!(resolved.is_err(), "{}: validation refused ({}) but resolve accepted", text, err),
            }
        }
    }
}
