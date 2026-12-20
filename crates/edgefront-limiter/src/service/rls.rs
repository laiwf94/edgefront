//! `envoy.service.ratelimit.v3.RateLimitService`: Envoy's global rate
//! limit filter, and any other client of the API, asking edgefront for a
//! decision.
//!
//! [`RateLimitService::decide`] answers a [`RateLimitRequest`] from a
//! [`DescriptorLimiter`] the way envoyproxy/ratelimit answers it:
//!
//! - The request must name a domain and carry at least one descriptor;
//!   otherwise the call fails with `INVALID_ARGUMENT` and the service's
//!   own messages, `rate limit domain must not be empty` and `rate limit
//!   descriptor list must not be empty`.
//! - Each descriptor adds its own `hits_addend` when it sets one (0 checks
//!   without counting), else the request's, else 1. With
//!   `is_negative_hits` the hits are given back instead, never taking a
//!   counter below zero.
//! - A descriptor's `limit` override is used instead of the configured
//!   limit for its entries, with its unit and `unit_multiplier`. An
//!   override without a unit fails the call with `INVALID_ARGUMENT`, as
//!   the service cannot count it either.
//! - There is one status per descriptor, in order. A descriptor with no
//!   limit is `OK` with no `current_limit` and nothing remaining; an
//!   unlimited one is `OK` with `limit_remaining` at `u32::MAX`. A limited
//!   one carries its `current_limit` (name, requests per unit, unit and,
//!   when over 1, the multiplier), what remains of it and
//!   `duration_until_reset`, the time to the end of its window. It is
//!   `OVER_LIMIT` once its counter passes the limit, except in shadow
//!   mode, where it stays `OK`.
//! - A descriptor whose limit has `quota_mode`, or every limited one in
//!   global quota mode (the service's `QUOTA_MODE`), belongs to a quota
//!   group: the descriptors with the same `backend_name` and
//!   `model_name_override` entries, or, with neither, the same entries. A
//!   group is over when any of its descriptors is.
//! - `overall_code` is `OVER_LIMIT` when any status outside quota groups
//!   is, or when there are quota groups and every one is over, so a
//!   caller can fail over between backends until all are spent. In global
//!   shadow mode (the service's `SHADOW_MODE`) it is `OK` while the
//!   statuses still say which descriptors are over.
//! - With [`ResponseHeaders`] set (the service's
//!   `LIMIT_RESPONSE_HEADERS_ENABLED`), `response_headers_to_add` carries
//!   `RateLimit-Limit`, `RateLimit-Remaining` and `RateLimit-Reset` for
//!   the descriptor closest to its limit: the last one outside quota
//!   groups over it, else the first with the least remaining. Envoy adds
//!   them to the response it sends downstream.
//! - With dynamic metadata on (the service's `RESPONSE_DYNAMIC_METADATA`),
//!   `dynamic_metadata` describes the request and what may still serve
//!   it: `domain`; `descriptors`, each with its `entries` as `key=value`,
//!   its `limit` override as Go's text format prints it and its own
//!   `hitsAddend`; the request's `hitsAddend` when not 0; `metadata`, the
//!   configured metadata of every descriptor under its limit and not in
//!   a spent quota group, merged in order (the first value of a key
//!   stays, maps join); and, when there are quota groups,
//!   `passedBackends`, the `backend_name` and `model_name_override` of
//!   each such descriptor that names them, once per group. Envoy puts it
//!   under the filter's name, so a route can pick its upstream from
//!   `%DYNAMIC_METADATA(envoy.filters.http.ratelimit:metadata:...)%`.
//!
//! [`RateLimitService::call`] serves the method over gRPC on tonic's
//! framing, with the messages encoded by prost through [`ProstCodec`];
//! any HTTP/2 server that hands it the request can serve it. As a
//! [`Frontend`] it is served by the shared
//! [`DecisionServer`](super::DecisionServer), under its admission control
//! and with its metrics, labelled `rls`. There the body is already whole,
//! so a call that is one uncompressed message which decodes is answered
//! straight from it ([`Frontend::answer_now`]): the message decoded from
//! the body's bytes, the answer encoded into one buffer of its exact size
//! behind its length prefix, and `grpc-status: 0` in the trailers, the
//! bytes tonic sends for it without its per-call decoder, encoder, 8 KiB
//! buffers, boxed bodies and futures. Anything else (another path, a
//! compressed or malformed message, more than one, a message over tonic's
//! 4 MiB default) goes through tonic as before, so it gets tonic's
//! answer.

use std::collections::HashMap;
use std::marker::PhantomData;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use prost::Message;
use tonic::codec::{Codec, DecodeBuf, Decoder, EncodeBuf, Encoder};
use tonic::server::{Grpc, UnaryService};
use tonic::{Request, Response, Status};

use super::proto::envoy::config::core::v3::HeaderValue;
use super::proto::envoy::extensions::common::ratelimit::v3::RateLimitDescriptor;
use super::proto::envoy::extensions::common::ratelimit::v3::rate_limit_descriptor::RateLimitOverride;
use super::proto::envoy::service::ratelimit::v3::rate_limit_response::{
    Code, DescriptorStatus, RateLimit, rate_limit,
};
use super::proto::envoy::service::ratelimit::v3::{RateLimitRequest, RateLimitResponse};
use super::proto::envoy::r#type::v3::RateLimitUnit;
use super::proto::google::protobuf;
use super::proto::google::protobuf::value::Kind;
use super::{Answer, Body, BoxFuture, Frontend, Outcome, Protocol};
use crate::descriptor::{
    self, DescriptorLimiter, LimitOverride, MetaValue, Query, Unit, merge_metadata,
};

/// The service's full name.
pub const SERVICE_NAME: &str = "envoy.service.ratelimit.v3.RateLimitService";

/// The path of its one method, `ShouldRateLimit`.
pub const SHOULD_RATE_LIMIT: &str = "/envoy.service.ratelimit.v3.RateLimitService/ShouldRateLimit";

/// The path prefix of the service's methods, which it owns on the shared
/// listener.
pub const PATH_PREFIX: &str = "/envoy.service.ratelimit.v3.RateLimitService/";

/// The largest message tonic's server decodes by default, and so the
/// largest [`Frontend::answer_now`] decodes itself.
const MAX_DECODED_MESSAGE: usize = 4 << 20;

/// The length prefix of a gRPC message: a compression flag and a
/// big-endian length.
const PREFIX_BYTES: usize = 5;

/// A tonic codec for prost messages: `E` is encoded, `D` decoded.
pub struct ProstCodec<E, D>(PhantomData<fn(E) -> D>);

impl<E, D> Default for ProstCodec<E, D> {
    fn default() -> Self {
        ProstCodec(PhantomData)
    }
}

/// [`ProstCodec`]'s encoder.
pub struct ProstEncoder<E>(PhantomData<fn(E)>);

/// [`ProstCodec`]'s decoder.
pub struct ProstDecoder<D>(PhantomData<fn() -> D>);

impl<E: Message + Send + 'static> Encoder for ProstEncoder<E> {
    type Item = E;
    type Error = Status;

    fn encode(&mut self, item: E, dst: &mut EncodeBuf<'_>) -> Result<(), Status> {
        // The buffer grows as it is written, so there is always room.
        item.encode(dst)
            .map_err(|e| Status::internal(e.to_string()))
    }
}

impl<D: Message + Default + Send + 'static> Decoder for ProstDecoder<D> {
    type Item = D;
    type Error = Status;

    fn decode(&mut self, src: &mut DecodeBuf<'_>) -> Result<Option<D>, Status> {
        D::decode(src)
            .map(Some)
            .map_err(|e| Status::internal(e.to_string()))
    }
}

impl<E, D> Codec for ProstCodec<E, D>
where
    E: Message + Send + 'static,
    D: Message + Default + Send + 'static,
{
    type Encode = E;
    type Decode = D;
    type Encoder = ProstEncoder<E>;
    type Decoder = ProstDecoder<D>;

    fn encoder(&mut self) -> ProstEncoder<E> {
        ProstEncoder(PhantomData)
    }

    fn decoder(&mut self) -> ProstDecoder<D> {
        ProstDecoder(PhantomData)
    }
}

/// The names of the headers a response asks Envoy to add, as the
/// service's `LIMIT_LIMIT_HEADER`, `LIMIT_REMAINING_HEADER` and
/// `LIMIT_RESET_HEADER` set them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResponseHeaders {
    pub limit: String,
    pub remaining: String,
    pub reset: String,
}

impl Default for ResponseHeaders {
    /// The service's defaults, from the IETF RateLimit header fields draft.
    fn default() -> Self {
        ResponseHeaders {
            limit: "RateLimit-Limit".to_owned(),
            remaining: "RateLimit-Remaining".to_owned(),
            reset: "RateLimit-Reset".to_owned(),
        }
    }
}

type Clock = dyn Fn() -> u64 + Send + Sync;

/// The rate limit service over a [`DescriptorLimiter`]. Cheap to clone:
/// clones share the limiter and its counters.
#[derive(Clone)]
pub struct RateLimitService {
    limiter: Arc<DescriptorLimiter>,
    headers: Option<Arc<ResponseHeaders>>,
    clock: Arc<Clock>,
    global_shadow: bool,
    global_quota: bool,
    dynamic_metadata: bool,
}

impl std::fmt::Debug for RateLimitService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RateLimitService")
            .field("limiter", &self.limiter)
            .field("headers", &self.headers)
            .field("global_shadow", &self.global_shadow)
            .field("global_quota", &self.global_quota)
            .field("dynamic_metadata", &self.dynamic_metadata)
            .finish_non_exhaustive()
    }
}

/// Unix time in whole seconds.
fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The response's unit for a limit's.
fn response_unit(u: Unit) -> rate_limit::Unit {
    match u {
        Unit::Second => rate_limit::Unit::Second,
        Unit::Minute => rate_limit::Unit::Minute,
        Unit::Hour => rate_limit::Unit::Hour,
        Unit::Day => rate_limit::Unit::Day,
        Unit::Week => rate_limit::Unit::Week,
        Unit::Month => rate_limit::Unit::Month,
        Unit::Year => rate_limit::Unit::Year,
    }
}

/// An override's unit, `None` for `UNKNOWN` or a number the API does not
/// define.
fn override_unit(n: i32) -> Option<Unit> {
    Some(match RateLimitUnit::try_from(n).ok()? {
        RateLimitUnit::Unknown => return None,
        RateLimitUnit::Second => Unit::Second,
        RateLimitUnit::Minute => Unit::Minute,
        RateLimitUnit::Hour => Unit::Hour,
        RateLimitUnit::Day => Unit::Day,
        RateLimitUnit::Month => Unit::Month,
        RateLimitUnit::Year => Unit::Year,
    })
}

fn clamp(n: u64) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// The descriptor entries that name a quota group's backend and model.
const BACKEND_NAME: &str = "backend_name";
const MODEL_NAME_OVERRIDE: &str = "model_name_override";

/// A quota descriptor's group, as the service keys it: its `backend_name`
/// and `model_name_override` values when it has either, else all its
/// entries, so unrelated descriptors never share a group.
fn quota_group(d: &RateLimitDescriptor) -> (String, Option<(&str, &str)>) {
    let (mut backend, mut model) = ("", "");
    let mut all = String::new();
    for e in &d.entries {
        match e.key.as_str() {
            BACKEND_NAME => backend = &e.value,
            MODEL_NAME_OVERRIDE => model = &e.value,
            _ => {}
        }
        all.push_str(&e.key);
        all.push('=');
        all.push_str(&e.value);
        all.push(';');
    }
    if backend.is_empty() && model.is_empty() {
        (all, None)
    } else {
        (format!("{backend}|{model}"), Some((backend, model)))
    }
}

fn string(s: impl Into<String>) -> protobuf::Value {
    protobuf::Value {
        kind: Some(Kind::StringValue(s.into())),
    }
}

fn number(n: f64) -> protobuf::Value {
    protobuf::Value {
        kind: Some(Kind::NumberValue(n)),
    }
}

fn list(values: Vec<protobuf::Value>) -> protobuf::Value {
    protobuf::Value {
        kind: Some(Kind::ListValue(protobuf::ListValue { values })),
    }
}

fn object(fields: HashMap<String, protobuf::Value>) -> protobuf::Value {
    protobuf::Value {
        kind: Some(Kind::StructValue(protobuf::Struct { fields })),
    }
}

/// A metadata value as a `google.protobuf.Value`.
fn meta_value(v: &MetaValue) -> protobuf::Value {
    protobuf::Value {
        kind: Some(match v {
            MetaValue::Null => Kind::NullValue(protobuf::NullValue::NullValue.into()),
            MetaValue::Bool(b) => Kind::BoolValue(*b),
            MetaValue::Number(n) => Kind::NumberValue(*n),
            MetaValue::String(s) => Kind::StringValue(s.clone()),
            MetaValue::List(l) => Kind::ListValue(protobuf::ListValue {
                values: l.iter().map(meta_value).collect(),
            }),
            MetaValue::Map(m) => Kind::StructValue(meta_struct(m)),
        }),
    }
}

fn meta_struct(m: &[(String, MetaValue)]) -> protobuf::Struct {
    protobuf::Struct {
        fields: m.iter().map(|(k, v)| (k.clone(), meta_value(v))).collect(),
    }
}

/// A limit override as Go's `String()` prints it, in protobuf's text
/// format on one line: `requests_per_unit:42 unit:HOUR
/// unit_multiplier:{value:2}`, fields at their zero value left out and an
/// enum number the API does not name printed as the number. Go inserts a
/// second space between fields at random to keep callers from relying on
/// the form; this prints one.
fn override_text(o: &RateLimitOverride) -> String {
    let mut parts = Vec::with_capacity(3);
    if o.requests_per_unit != 0 {
        parts.push(format!("requests_per_unit:{}", o.requests_per_unit));
    }
    if o.unit != 0 {
        parts.push(match RateLimitUnit::try_from(o.unit) {
            Ok(u) => format!("unit:{}", u.as_str_name()),
            Err(_) => format!("unit:{}", o.unit),
        });
    }
    if let Some(m) = o.unit_multiplier {
        parts.push(if m.value == 0 {
            "unit_multiplier:{}".to_owned()
        } else {
            format!("unit_multiplier:{{value:{}}}", m.value)
        });
    }
    parts.join(" ")
}

/// A request descriptor in the response's dynamic metadata.
fn descriptor_value(d: &RateLimitDescriptor) -> protobuf::Value {
    let mut fields = HashMap::with_capacity(3);
    fields.insert(
        "entries".to_owned(),
        list(
            d.entries
                .iter()
                .map(|e| string(format!("{}={}", e.key, e.value)))
                .collect(),
        ),
    );
    if let Some(o) = &d.limit {
        fields.insert("limit".to_owned(), string(override_text(o)));
    }
    if let Some(h) = d.hits_addend {
        fields.insert("hitsAddend".to_owned(), number(h.value as f64));
    }
    object(fields)
}

fn header(key: &str, value: u64) -> HeaderValue {
    HeaderValue {
        key: key.to_owned(),
        value: value.to_string(),
        raw_value: Vec::new(),
    }
}

impl RateLimitService {
    /// The service answering from `limiter`, on the system clock, adding
    /// no response headers.
    pub fn new(limiter: Arc<DescriptorLimiter>) -> Self {
        RateLimitService {
            limiter,
            headers: None,
            clock: Arc::new(unix_now),
            global_shadow: false,
            global_quota: false,
            dynamic_metadata: false,
        }
    }

    /// Puts every limited descriptor in quota mode, as the service's
    /// `QUOTA_MODE` does, whatever its own `quota_mode` says.
    #[must_use]
    pub fn with_global_quota_mode(mut self, on: bool) -> Self {
        self.global_quota = on;
        self
    }

    /// Returns `dynamic_metadata` on every response, as the service's
    /// `RESPONSE_DYNAMIC_METADATA` does. See the module docs.
    #[must_use]
    pub fn with_response_dynamic_metadata(mut self, on: bool) -> Self {
        self.dynamic_metadata = on;
        self
    }

    /// Answers `OK` overall to every request, as the service's
    /// `SHADOW_MODE` does: descriptors are still counted and their
    /// statuses still say `OVER_LIMIT`, so the effect of the limits can be
    /// watched before they are enforced.
    #[must_use]
    pub fn with_global_shadow_mode(mut self, on: bool) -> Self {
        self.global_shadow = on;
        self
    }

    /// Asks Envoy to add the RateLimit headers, under `headers`' names.
    #[must_use]
    pub fn with_response_headers(mut self, headers: ResponseHeaders) -> Self {
        self.headers = Some(Arc::new(headers));
        self
    }

    /// Reads Unix seconds from `clock` instead of the system clock.
    #[must_use]
    pub fn with_clock(mut self, clock: impl Fn() -> u64 + Send + Sync + 'static) -> Self {
        self.clock = Arc::new(clock);
        self
    }

    pub fn limiter(&self) -> &Arc<DescriptorLimiter> {
        &self.limiter
    }

    /// `ShouldRateLimit` on one request, at the clock's time.
    pub fn decide(&self, req: &RateLimitRequest) -> Result<RateLimitResponse, Status> {
        self.decide_at(req, (self.clock)())
    }

    /// `ShouldRateLimit` on one request at `now_secs`, Unix time.
    pub fn decide_at(
        &self,
        req: &RateLimitRequest,
        now_secs: u64,
    ) -> Result<RateLimitResponse, Status> {
        self.decide_into(req, now_secs, None)
    }

    /// [`decide_at`](Self::decide_at), writing each descriptor's quota
    /// group into `groups` when it is set.
    fn decide_into(
        &self,
        req: &RateLimitRequest,
        now_secs: u64,
        groups: Option<&mut Vec<Option<usize>>>,
    ) -> Result<RateLimitResponse, Status> {
        if req.domain.is_empty() {
            return Err(Status::invalid_argument(
                "rate limit domain must not be empty",
            ));
        }
        if req.descriptors.is_empty() {
            return Err(Status::invalid_argument(
                "rate limit descriptor list must not be empty",
            ));
        }
        let request_hits = u64::from(req.hits_addend.max(1));
        let entries: Vec<Vec<(&str, &str)>> = req
            .descriptors
            .iter()
            .map(|d| {
                d.entries
                    .iter()
                    .map(|e| (e.key.as_str(), e.value.as_str()))
                    .collect()
            })
            .collect();
        let mut queries = Vec::with_capacity(entries.len());
        for (i, (d, entries)) in req.descriptors.iter().zip(&entries).enumerate() {
            let limit_override = match &d.limit {
                None => None,
                Some(o) => Some(LimitOverride {
                    requests_per_unit: u64::from(o.requests_per_unit),
                    unit: override_unit(o.unit).ok_or_else(|| {
                        Status::invalid_argument(format!(
                            "descriptor {i}: limit override has no valid unit ({})",
                            o.unit
                        ))
                    })?,
                    unit_multiplier: o.unit_multiplier.map_or(1, |m| m.value.max(1)),
                }),
            };
            queries.push(Query {
                entries,
                hits: d.hits_addend.map_or(request_hits, |h| h.value),
                negative: d.is_negative_hits,
                limit_override,
            });
        }
        let decision = self.limiter.decide(&req.domain, &queries, now_secs);
        Ok(self.response(req, &decision, groups))
    }

    /// [`decide`](Self::decide), with the quota group of each descriptor:
    /// `None` outside quota groups (no limit, unlimited, or limited
    /// without quota mode), else the group's index in the order groups
    /// first appear. The HTTP JSON API (`service::http_api`) works out
    /// when an over-limit request may retry from it.
    pub fn decide_grouped(
        &self,
        req: &RateLimitRequest,
    ) -> Result<(RateLimitResponse, Vec<Option<usize>>), Status> {
        self.decide_grouped_at(req, (self.clock)())
    }

    /// [`decide_grouped`](Self::decide_grouped) at `now_secs`, Unix time.
    pub fn decide_grouped_at(
        &self,
        req: &RateLimitRequest,
        now_secs: u64,
    ) -> Result<(RateLimitResponse, Vec<Option<usize>>), Status> {
        let mut groups = Vec::new();
        let response = self.decide_into(req, now_secs, Some(&mut groups))?;
        Ok((response, groups))
    }

    /// The v3 response for a decision on `req`, writing each
    /// descriptor's quota group into `groups_out` when it is set.
    fn response(
        &self,
        req: &RateLimitRequest,
        decision: &descriptor::Response<'_>,
        groups_out: Option<&mut Vec<Option<usize>>>,
    ) -> RateLimitResponse {
        let statuses: Vec<DescriptorStatus> = decision
            .statuses
            .iter()
            .map(|s| {
                let code = if s.over_limit {
                    Code::OverLimit
                } else {
                    Code::Ok
                };
                match &s.limit {
                    // No limit, or unlimited: no current limit to report.
                    Some(l) if !l.unlimited => DescriptorStatus {
                        code: code.into(),
                        current_limit: Some(RateLimit {
                            name: l.name.clone().unwrap_or_default(),
                            requests_per_unit: clamp(l.requests_per_unit),
                            unit: l
                                .unit
                                .map_or(rate_limit::Unit::Unknown, response_unit)
                                .into(),
                            unit_multiplier: (l.unit_multiplier > 1).then_some(
                                protobuf::UInt32Value {
                                    value: l.unit_multiplier,
                                },
                            ),
                        }),
                        limit_remaining: clamp(s.limit_remaining),
                        duration_until_reset: Some(protobuf::Duration {
                            seconds: i64::try_from(s.reset_secs).unwrap_or(i64::MAX),
                            nanos: 0,
                        }),
                        quota: None,
                    },
                    Some(_) => DescriptorStatus {
                        code: code.into(),
                        limit_remaining: u32::MAX,
                        ..DescriptorStatus::default()
                    },
                    None => DescriptorStatus {
                        code: code.into(),
                        ..DescriptorStatus::default()
                    },
                }
            })
            .collect();
        // The descriptor closest to its limit, for the headers: the last
        // over it outside quota groups, else the first with the least
        // remaining. A status left at u32::MAX remaining is never closer.
        let mut closest: Option<(&DescriptorStatus, u64)> = None;
        let mut min_remaining = u32::MAX;
        // Descriptors under their limit, in order, and quota groups: key,
        // whether spent, and each quota descriptor's group.
        let mut passed = Vec::with_capacity(statuses.len());
        let mut groups: Vec<(String, bool)> = Vec::new();
        let mut group_of: Vec<Option<usize>> = Vec::new();
        let mut failed = false;
        for (i, (st, s)) in statuses.iter().zip(&decision.statuses).enumerate() {
            if st.current_limit.is_some() && st.limit_remaining < min_remaining {
                closest = Some((st, s.reset_secs));
                min_remaining = st.limit_remaining;
            }
            // No limit, or replaced, passes, in a quota group only when
            // every descriptor is in quota mode.
            let (quota, over) = match &s.limit {
                Some(l) if l.unlimited => continue,
                Some(l) => (self.global_quota || l.quota_mode, s.over_limit),
                None => (self.global_quota, false),
            };
            if !over {
                passed.push(i);
            }
            if quota {
                let key = quota_group(&req.descriptors[i]).0;
                let g = match groups.iter().position(|(k, _)| *k == key) {
                    Some(g) => g,
                    None => {
                        groups.push((key, false));
                        groups.len() - 1
                    }
                };
                groups[g].1 |= over;
                group_of.resize(i + 1, None);
                group_of[i] = Some(g);
            } else if over {
                failed = true;
                closest = Some((st, s.reset_secs));
                min_remaining = 0;
            }
        }
        if let Some(out) = groups_out {
            out.clear();
            out.extend_from_slice(&group_of);
            out.resize(statuses.len(), None);
        }
        let quota_spent = !groups.is_empty() && groups.iter().all(|(_, spent)| *spent);
        let over_limit = failed || quota_spent;

        let mut response_headers_to_add = Vec::new();
        if let (Some(names), Some((st, reset))) = (&self.headers, closest) {
            let limit = st.current_limit.as_ref().map_or(0, |l| l.requests_per_unit);
            response_headers_to_add = vec![
                header(&names.limit, u64::from(limit)),
                header(&names.remaining, u64::from(st.limit_remaining)),
                header(&names.reset, reset),
            ];
        }
        let dynamic_metadata = self.dynamic_metadata.then(|| {
            // Only descriptors that can still serve: a passed one in a
            // spent quota group cannot.
            let available: Vec<usize> = passed
                .into_iter()
                .filter(|&i| {
                    group_of
                        .get(i)
                        .copied()
                        .flatten()
                        .is_none_or(|g| !groups[g].1)
                })
                .collect();
            self.dynamic_metadata(req, decision, &available, !groups.is_empty())
        });
        RateLimitResponse {
            overall_code: if over_limit && !self.global_shadow {
                Code::OverLimit
            } else {
                Code::Ok
            }
            .into(),
            statuses,
            response_headers_to_add,
            dynamic_metadata,
            ..RateLimitResponse::default()
        }
    }

    /// The response's dynamic metadata, `available` being the descriptors
    /// that may still serve the request. See the module docs.
    fn dynamic_metadata(
        &self,
        req: &RateLimitRequest,
        decision: &descriptor::Response<'_>,
        available: &[usize],
        quota: bool,
    ) -> protobuf::Struct {
        let mut fields = HashMap::with_capacity(5);
        fields.insert("domain".to_owned(), string(req.domain.clone()));
        fields.insert(
            "descriptors".to_owned(),
            list(req.descriptors.iter().map(descriptor_value).collect()),
        );
        if req.hits_addend != 0 {
            fields.insert("hitsAddend".to_owned(), number(f64::from(req.hits_addend)));
        }
        let mut merged = Vec::new();
        for &i in available {
            if let Some(m) = decision.statuses[i]
                .limit
                .as_ref()
                .and_then(|l| l.metadata.as_ref())
            {
                merge_metadata(&mut merged, m);
            }
        }
        if !merged.is_empty() {
            fields.insert(
                "metadata".to_owned(),
                protobuf::Value {
                    kind: Some(Kind::StructValue(meta_struct(&merged))),
                },
            );
        }
        if quota {
            let mut seen = Vec::new();
            let mut backends = Vec::new();
            for &i in available {
                let (key, names) = quota_group(&req.descriptors[i]);
                let Some((backend, model)) = names else {
                    continue;
                };
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                backends.push(object(HashMap::from([
                    (BACKEND_NAME.to_owned(), string(backend)),
                    (MODEL_NAME_OVERRIDE.to_owned(), string(model)),
                ])));
            }
            if !backends.is_empty() {
                fields.insert("passedBackends".to_owned(), list(backends));
            }
        }
        protobuf::Struct { fields }
    }

    /// Serves one gRPC request: `ShouldRateLimit` at [`SHOULD_RATE_LIMIT`],
    /// `UNIMPLEMENTED` for any other path. The caller wraps its request
    /// body with [`tonic::body::Body::new`].
    pub async fn call(&self, req: http::Request<tonic::body::Body>) -> http::Response<Body> {
        self.answer(req).await.response
    }

    /// [`call`](Self::call), with how the call ended: the overall code
    /// of the answer, [`Outcome::Invalid`] for a call that could not be
    /// decoded or decided as sent (no method at its path, a malformed
    /// message, no domain or descriptors, an override without a unit), and
    /// [`Outcome::Error`] for any other failure.
    pub async fn answer(&self, req: http::Request<tonic::body::Body>) -> Answer {
        if req.uri().path() != SHOULD_RATE_LIMIT {
            return Answer {
                response: Status::unimplemented(format!(
                    "{} is not a method of {SERVICE_NAME}",
                    req.uri().path()
                ))
                .into_http(),
                outcome: Outcome::Invalid,
            };
        }
        // tonic decodes the message before calling the method, so a call
        // the method never sees was not one it could decode.
        let outcome = Arc::new(AtomicU8::new(Outcome::Invalid as u8));
        let mut grpc = Grpc::new(ProstCodec::<RateLimitResponse, RateLimitRequest>::default());
        let response = grpc
            .unary(
                ShouldRateLimit {
                    service: self.clone(),
                    outcome: outcome.clone(),
                },
                req,
            )
            .await;
        Answer {
            response: response.map(Body::from),
            outcome: Outcome::from_u8(outcome.load(Ordering::Relaxed)),
        }
    }

    /// `ShouldRateLimit` on a call whose body is whole, as tonic would
    /// answer it, when the body is one uncompressed message of at most
    /// tonic's limit that decodes; `None` leaves the call to tonic. See
    /// the module docs.
    pub fn answer_whole(&self, req: &http::Request<bytes::Bytes>) -> Option<Answer> {
        if req.uri().path() != SHOULD_RATE_LIMIT || req.headers().contains_key("grpc-encoding") {
            return None;
        }
        let (prefix, message) = req.body().split_first_chunk::<PREFIX_BYTES>()?;
        let [compressed, len @ ..] = *prefix;
        if compressed != 0
            || message.len() > MAX_DECODED_MESSAGE
            || usize::try_from(u32::from_be_bytes(len)).ok()? != message.len()
        {
            return None;
        }
        let message = RateLimitRequest::decode(message).ok()?;
        let decided = self.decide(&message);
        let outcome = outcome_of(&decided);
        let response = match decided {
            Ok(r) => grpc_ok(&r),
            Err(status) => status.into_http(),
        };
        Some(Answer { response, outcome })
    }
}

/// How a decision ended, for the metrics.
fn outcome_of(decided: &Result<RateLimitResponse, Status>) -> Outcome {
    match decided {
        Ok(r) if r.overall_code == i32::from(Code::OverLimit) => Outcome::OverLimit,
        Ok(_) => Outcome::Ok,
        Err(s) if s.code() == tonic::Code::InvalidArgument => Outcome::Invalid,
        Err(_) => Outcome::Error,
    }
}

/// The answer to a call that succeeded with `message`, as tonic writes
/// it: `content-type: application/grpc`, the message behind its length
/// prefix, and `grpc-status: 0` in the trailers.
fn grpc_ok(message: &RateLimitResponse) -> http::Response<Body> {
    let len = message.encoded_len();
    let Ok(prefix) = u32::try_from(len) else {
        return Status::resource_exhausted("response message too large").into_http();
    };
    let mut framed = bytes::BytesMut::with_capacity(PREFIX_BYTES + len);
    framed.extend_from_slice(&[0]);
    framed.extend_from_slice(&prefix.to_be_bytes());
    // The buffer has room for exactly the message.
    message.encode_raw(&mut framed);
    let mut response = http::Response::new(Body::grpc_ok(framed.freeze()));
    response.headers_mut().insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_static("application/grpc"),
    );
    response
}

impl Frontend for RateLimitService {
    fn name(&self) -> &'static str {
        "rls"
    }

    fn path_prefix(&self) -> &str {
        PATH_PREFIX
    }

    fn protocol(&self) -> Protocol {
        Protocol::Grpc
    }

    fn call(&self, req: http::Request<bytes::Bytes>) -> BoxFuture<'_, Answer> {
        Box::pin(self.answer(req.map(|b| tonic::body::Body::new(http_body_util::Full::new(b)))))
    }

    fn answer_now(&self, req: &http::Request<bytes::Bytes>) -> Option<Answer> {
        self.answer_whole(req)
    }
}

/// `ShouldRateLimit` as a tonic unary service, recording how each call
/// ended in `outcome`.
struct ShouldRateLimit {
    service: RateLimitService,
    outcome: Arc<AtomicU8>,
}

impl UnaryService<RateLimitRequest> for ShouldRateLimit {
    type Response = RateLimitResponse;
    type Future = std::future::Ready<Result<Response<RateLimitResponse>, Status>>;

    fn call(&mut self, req: Request<RateLimitRequest>) -> Self::Future {
        let decided = self.service.decide(req.get_ref());
        self.outcome
            .store(outcome_of(&decided) as u8, Ordering::Relaxed);
        std::future::ready(decided.map(Response::new))
    }
}

#[cfg(test)]
mod tests;
