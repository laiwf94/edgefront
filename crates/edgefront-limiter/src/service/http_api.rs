//! The HTTP JSON decision API: any client that can send a POST asks
//! edgefront for a decision, on the same engine as the Envoy rate limit
//! service ([`RateLimitService`]) and on the same listener
//! ([`DecisionServer`](super::DecisionServer)), under its admission
//! control and with its metrics, labelled `http`.
//!
//! # Requests
//!
//! `POST /v1/decide` takes one request:
//!
//! ```json
//! {
//!   "domain": "api",
//!   "descriptors": [
//!     {"entries": [{"key": "remote_address", "value": "203.0.113.7"}]},
//!     {"entries": [{"key": "path", "value": "/login"}], "hits": 0},
//!     {"entries": [{"key": "user", "value": "u1"}],
//!      "limit": {"requests_per_unit": 100, "unit": "hour"}}
//!   ],
//!   "hits": 1
//! }
//! ```
//!
//! - `domain` and `descriptors` are required; each descriptor's
//!   `entries` is a list of `key` and `value` pairs, matched against the
//!   configured descriptor tree exactly as a `ShouldRateLimit` call's.
//! - `hits` on a descriptor is what it adds to its counter, else the
//!   request's `hits`, else 1. Unlike the gRPC API's `hits_addend`, 0
//!   here means 0: the descriptor is checked without being counted.
//! - `negative_hits: true` on a descriptor gives its hits back instead,
//!   never taking a counter below zero.
//! - `limit` on a descriptor replaces the configured limit for it:
//!   `requests_per_unit`, `unit` (`second`, `minute`, `hour`, `day`,
//!   `month` or `year`) and an optional `unit_multiplier`.
//!
//! `POST /v1/decide/batch` takes `{"requests": [...]}`, a list of such
//! requests, at most [`DEFAULT_MAX_BATCH`] by default, decided one after
//! another in order.
//!
//! The body is checked by serde before anything is counted: a field of
//! the wrong type, a missing one or one this API does not know fails the
//! whole request with `400` and serde's message, which names the field
//! and where it is. A content type other than JSON (`application/json`
//! or any `+json` type) is `415`; none at all is taken as JSON, so a
//! bare `curl -d` works. Any method but `POST` is `405` with
//! `Allow: POST`, and any other path under `/v1/` is `404`. Every error
//! is a JSON object with one field, `error`.
//!
//! # Answers
//!
//! A decision is answered `200`, allowed or not:
//!
//! ```json
//! {"allow": false, "remaining": 0, "reset": 37, "retry_after": 37,
//!  "descriptors": [
//!    {"allow": false, "remaining": 0, "reset": 37,
//!     "limit": {"name": "per_ip", "requests_per_unit": 10, "unit": "minute", "unit_multiplier": 1}},
//!    {"allow": true, "remaining": null, "reset": null, "limit": null}]}
//! ```
//!
//! - `allow` is the gRPC answer's `overall_code`: false when a descriptor
//!   outside quota groups is over its limit, or every quota group is
//!   spent, and never in global shadow mode.
//! - `remaining` and `reset` (seconds until its window ends) are those of
//!   the descriptor closest to its limit, the one the gRPC service's
//!   `RateLimit-*` headers describe: the last over its limit outside quota
//!   groups, else the first with the least remaining. Both are `null`
//!   when no descriptor was limited.
//! - `retry_after` is 0 when allowed; otherwise the seconds until the
//!   request could pass: every over-limit descriptor outside quota groups
//!   must reach the end of its window, and, when every quota group is
//!   spent, the first group whose over-limit descriptors all reach theirs.
//! - `descriptors` has one decision per descriptor, in order: `allow`,
//!   its own `remaining` and `reset`, and the `limit` that applied, all
//!   `null` for a descriptor with no limit or an unlimited one.
//!
//! As in the gRPC API, counts are 32-bit: a remaining count or limit over
//! 4,294,967,295 is reported as that.
//!
//! A batch is answered `200` with `{"results": [...]}`, one per request
//! in order: a decision, or `{"error": "..."}` for a request that names
//! no domain or descriptors, which is then not counted, while the others
//! are.

use bytes::Bytes;
use http::{HeaderValue, Method, Request, Response, StatusCode, header};
use serde::{Deserialize, Serialize};

use super::proto::envoy::extensions::common::ratelimit::v3::RateLimitDescriptor;
use super::proto::envoy::extensions::common::ratelimit::v3::rate_limit_descriptor::{
    Entry as ProtoEntry, RateLimitOverride,
};
use super::proto::envoy::service::ratelimit::v3::RateLimitRequest;
use super::proto::envoy::service::ratelimit::v3::rate_limit_response::{
    Code, DescriptorStatus, rate_limit,
};
use super::proto::envoy::r#type::v3::RateLimitUnit;
use super::proto::google::protobuf;
use super::rls::RateLimitService;
use super::{Answer, Body, BoxFuture, Frontend, Outcome, Protocol, full};

/// The path prefix the API owns on the shared listener.
pub const PATH_PREFIX: &str = "/v1/";

/// One decision.
pub const DECIDE_PATH: &str = "/v1/decide";

/// Several decisions in one request.
pub const BATCH_PATH: &str = "/v1/decide/batch";

/// The most requests a batch may carry unless
/// [`HttpApi::with_max_batch`] says otherwise.
pub const DEFAULT_MAX_BATCH: usize = 1000;

/// A decision request, as `POST /v1/decide` takes it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DecideRequest {
    pub domain: String,
    pub descriptors: Vec<Descriptor>,
    /// Hits for every descriptor without its own; 1 when absent.
    #[serde(default)]
    pub hits: Option<u64>,
}

/// One descriptor of a [`DecideRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Descriptor {
    pub entries: Vec<Entry>,
    /// Hits to add; 0 checks without counting.
    #[serde(default)]
    pub hits: Option<u64>,
    /// Give the hits back instead of taking them.
    #[serde(default)]
    pub negative_hits: bool,
    /// The caller's limit, used instead of the configured one.
    #[serde(default)]
    pub limit: Option<Limit>,
}

/// A descriptor entry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub key: String,
    pub value: String,
}

/// A limit a request brings for one of its descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Limit {
    pub requests_per_unit: u32,
    pub unit: LimitUnit,
    /// Units per window; 1 when absent or 0.
    #[serde(default)]
    pub unit_multiplier: Option<u32>,
}

/// The units a request's limit may use: those of the gRPC API's
/// overrides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LimitUnit {
    Second,
    Minute,
    Hour,
    Day,
    Month,
    Year,
}

impl LimitUnit {
    fn proto(self) -> RateLimitUnit {
        match self {
            LimitUnit::Second => RateLimitUnit::Second,
            LimitUnit::Minute => RateLimitUnit::Minute,
            LimitUnit::Hour => RateLimitUnit::Hour,
            LimitUnit::Day => RateLimitUnit::Day,
            LimitUnit::Month => RateLimitUnit::Month,
            LimitUnit::Year => RateLimitUnit::Year,
        }
    }
}

/// A batch request, as `POST /v1/decide/batch` takes it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchRequest {
    pub requests: Vec<DecideRequest>,
}

/// The answer to a [`DecideRequest`]. See the module docs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Decision {
    pub allow: bool,
    pub remaining: Option<u64>,
    pub reset: Option<u64>,
    pub retry_after: u64,
    pub descriptors: Vec<DescriptorDecision>,
}

/// One descriptor's part of a [`Decision`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DescriptorDecision {
    pub allow: bool,
    pub remaining: Option<u64>,
    pub reset: Option<u64>,
    pub limit: Option<AppliedLimit>,
}

/// The limit that applied to a descriptor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AppliedLimit {
    /// The configured limit's name, when it has one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub requests_per_unit: u64,
    /// `second`, `minute`, `hour`, `day`, `week`, `month` or `year`;
    /// `unknown` for a configured limit without one.
    pub unit: &'static str,
    pub unit_multiplier: u32,
}

/// One answer of a batch: a decision, or why the request was not decided.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum BatchResult {
    Decision(Decision),
    Error { error: String },
}

/// The answer to a [`BatchRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct BatchResponse {
    pub results: Vec<BatchResult>,
}

/// The API over a [`RateLimitService`]. Cheap to clone.
#[derive(Debug, Clone)]
pub struct HttpApi {
    service: RateLimitService,
    max_batch: usize,
}

fn unit_name(n: i32) -> &'static str {
    match rate_limit::Unit::try_from(n) {
        Ok(rate_limit::Unit::Second) => "second",
        Ok(rate_limit::Unit::Minute) => "minute",
        Ok(rate_limit::Unit::Hour) => "hour",
        Ok(rate_limit::Unit::Day) => "day",
        Ok(rate_limit::Unit::Week) => "week",
        Ok(rate_limit::Unit::Month) => "month",
        Ok(rate_limit::Unit::Year) => "year",
        Ok(rate_limit::Unit::Unknown) | Err(_) => "unknown",
    }
}

fn over(st: &DescriptorStatus) -> bool {
    st.code == i32::from(Code::OverLimit)
}

fn reset_of(st: &DescriptorStatus) -> u64 {
    st.duration_until_reset
        .as_ref()
        .map_or(0, |d| u64::try_from(d.seconds).unwrap_or(0))
}

/// A JSON answer.
fn json(status: StatusCode, value: &impl Serialize) -> Response<Body> {
    // Every type serialized here is plain data with string keys, which
    // serde_json always writes.
    let bytes = serde_json::to_vec(value).unwrap_or_default();
    let mut r = Response::new(full(Bytes::from(bytes)));
    *r.status_mut() = status;
    r.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    r
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    error: &'a str,
}

fn error(status: StatusCode, message: &str) -> Answer {
    Answer {
        response: json(status, &ErrorBody { error: message }),
        outcome: Outcome::Invalid,
    }
}

/// Whether a content type is JSON: `application/json` or a `+json` type,
/// with any parameters.
fn is_json(value: &HeaderValue) -> bool {
    let Ok(v) = value.to_str() else {
        return false;
    };
    let essence = v.split(';').next().unwrap_or("").trim();
    let Some((kind, subtype)) = essence.split_once('/') else {
        return false;
    };
    kind.eq_ignore_ascii_case("application")
        && (subtype.eq_ignore_ascii_case("json")
            || subtype.len() > 5
                && subtype.as_bytes()[subtype.len() - 5..].eq_ignore_ascii_case(b"+json"))
}

/// The gRPC API's request for `req`. Every descriptor carries its own
/// hits, so 0 counts nothing.
fn to_proto(req: DecideRequest) -> RateLimitRequest {
    let hits = req.hits;
    RateLimitRequest {
        domain: req.domain,
        descriptors: req
            .descriptors
            .into_iter()
            .map(|d| RateLimitDescriptor {
                entries: d
                    .entries
                    .into_iter()
                    .map(|e| ProtoEntry {
                        key: e.key,
                        value: e.value,
                    })
                    .collect(),
                limit: d.limit.map(|l| RateLimitOverride {
                    requests_per_unit: l.requests_per_unit,
                    unit: l.unit.proto().into(),
                    unit_multiplier: l
                        .unit_multiplier
                        .map(|value| protobuf::UInt32Value { value }),
                }),
                hits_addend: Some(protobuf::UInt64Value {
                    value: d.hits.or(hits).unwrap_or(1),
                }),
                is_negative_hits: d.negative_hits,
            })
            .collect(),
        hits_addend: 0,
    }
}

impl HttpApi {
    /// The API answering from `service`, which it shares counters and
    /// whole-response settings (shadow and quota mode) with. Dynamic
    /// metadata, which this API does not return, is turned off in its
    /// copy.
    pub fn new(service: RateLimitService) -> HttpApi {
        HttpApi {
            service: service.with_response_dynamic_metadata(false),
            max_batch: DEFAULT_MAX_BATCH,
        }
    }

    /// Allows at most `n` requests in a batch.
    #[must_use]
    pub fn with_max_batch(mut self, n: usize) -> HttpApi {
        self.max_batch = n;
        self
    }

    pub fn service(&self) -> &RateLimitService {
        &self.service
    }

    /// Decides one request, or says why it cannot be decided as sent.
    pub fn decide(&self, req: DecideRequest) -> Result<Decision, String> {
        let req = to_proto(req);
        let (response, groups) = self
            .service
            .decide_grouped(&req)
            .map_err(|s| s.message().to_owned())?;
        let allow = response.overall_code != i32::from(Code::OverLimit);
        let statuses = &response.statuses;

        // The descriptor closest to its limit, as the gRPC service picks
        // it for its headers.
        let mut closest: Option<&DescriptorStatus> = None;
        let mut min_remaining = u32::MAX;
        // When the request may pass again: every over-limit descriptor
        // outside quota groups at the end of its window, and per quota
        // group the latest end among its over-limit descriptors.
        let mut outside = 0;
        let mut group_ends: Vec<Option<u64>> = Vec::new();
        for (st, group) in statuses.iter().zip(&groups) {
            if st.current_limit.is_some() && st.limit_remaining < min_remaining {
                closest = Some(st);
                min_remaining = st.limit_remaining;
            }
            match group {
                Some(g) => {
                    if group_ends.len() <= *g {
                        group_ends.resize(g + 1, None);
                    }
                    if over(st) {
                        let end = group_ends[*g].get_or_insert(0);
                        *end = (*end).max(reset_of(st));
                    }
                }
                None if over(st) => {
                    outside = outside.max(reset_of(st));
                    closest = Some(st);
                    min_remaining = 0;
                }
                None => {}
            }
        }
        let retry_after = if allow {
            0
        } else {
            // Spent groups only count when every group is spent; then the
            // first to recover lets the request through.
            let quota = if !group_ends.is_empty() && group_ends.iter().all(Option::is_some) {
                group_ends.iter().flatten().copied().min().unwrap_or(0)
            } else {
                0
            };
            outside.max(quota)
        };
        let descriptors = statuses
            .iter()
            .map(|st| match &st.current_limit {
                Some(l) => DescriptorDecision {
                    allow: !over(st),
                    remaining: Some(u64::from(st.limit_remaining)),
                    reset: Some(reset_of(st)),
                    limit: Some(AppliedLimit {
                        name: (!l.name.is_empty()).then(|| l.name.clone()),
                        requests_per_unit: u64::from(l.requests_per_unit),
                        unit: unit_name(l.unit),
                        unit_multiplier: l.unit_multiplier.map_or(1, |m| m.value),
                    }),
                },
                None => DescriptorDecision {
                    allow: !over(st),
                    remaining: None,
                    reset: None,
                    limit: None,
                },
            })
            .collect();
        Ok(Decision {
            allow,
            remaining: closest.map(|st| u64::from(st.limit_remaining)),
            reset: closest.map(reset_of),
            retry_after,
            descriptors,
        })
    }

    /// Decides every request of a batch, in order.
    pub fn decide_batch(&self, batch: BatchRequest) -> BatchResponse {
        BatchResponse {
            results: batch
                .requests
                .into_iter()
                .map(|r| match self.decide(r) {
                    Ok(d) => BatchResult::Decision(d),
                    Err(error) => BatchResult::Error { error },
                })
                .collect(),
        }
    }

    /// Answers one request whose body is whole. See the module docs.
    pub fn answer(&self, req: &Request<Bytes>) -> Answer {
        let path = req.uri().path();
        let batch = match path {
            DECIDE_PATH => false,
            BATCH_PATH => true,
            _ => {
                return error(
                    StatusCode::NOT_FOUND,
                    &format!("no decision API at {path}; use POST {DECIDE_PATH} or {BATCH_PATH}"),
                );
            }
        };
        if req.method() != Method::POST {
            let mut a = error(
                StatusCode::METHOD_NOT_ALLOWED,
                &format!("{path} takes POST, not {}", req.method()),
            );
            a.response
                .headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static("POST"));
            return a;
        }
        if let Some(ct) = req.headers().get(header::CONTENT_TYPE)
            && !is_json(ct)
        {
            return error(
                StatusCode::UNSUPPORTED_MEDIA_TYPE,
                "the body must be JSON (content-type: application/json)",
            );
        }
        if batch {
            let batch: BatchRequest = match serde_json::from_slice(req.body()) {
                Ok(b) => b,
                Err(e) => return error(StatusCode::BAD_REQUEST, &format!("invalid body: {e}")),
            };
            if batch.requests.len() > self.max_batch {
                return error(
                    StatusCode::BAD_REQUEST,
                    &format!(
                        "a batch may carry at most {} requests, not {}",
                        self.max_batch,
                        batch.requests.len()
                    ),
                );
            }
            let response = self.decide_batch(batch);
            let decisions = || {
                response.results.iter().filter_map(|r| match r {
                    BatchResult::Decision(d) => Some(d),
                    BatchResult::Error { .. } => None,
                })
            };
            let outcome = if decisions().any(|d| !d.allow) {
                Outcome::OverLimit
            } else if decisions().next().is_none() && !response.results.is_empty() {
                Outcome::Invalid
            } else {
                Outcome::Ok
            };
            return Answer {
                response: json(StatusCode::OK, &response),
                outcome,
            };
        }
        let request: DecideRequest = match serde_json::from_slice(req.body()) {
            Ok(r) => r,
            Err(e) => return error(StatusCode::BAD_REQUEST, &format!("invalid body: {e}")),
        };
        match self.decide(request) {
            Ok(d) => Answer {
                outcome: if d.allow {
                    Outcome::Ok
                } else {
                    Outcome::OverLimit
                },
                response: json(StatusCode::OK, &d),
            },
            Err(e) => error(StatusCode::BAD_REQUEST, &e),
        }
    }
}

impl Frontend for HttpApi {
    fn name(&self) -> &'static str {
        "http"
    }

    fn path_prefix(&self) -> &str {
        PATH_PREFIX
    }

    fn protocol(&self) -> Protocol {
        Protocol::Http
    }

    fn call(&self, req: Request<Bytes>) -> BoxFuture<'_, Answer> {
        let answer = self.answer(&req);
        Box::pin(std::future::ready(answer))
    }

    fn answer_now(&self, req: &Request<Bytes>) -> Option<Answer> {
        Some(self.answer(req))
    }
}

#[cfg(test)]
mod tests;
