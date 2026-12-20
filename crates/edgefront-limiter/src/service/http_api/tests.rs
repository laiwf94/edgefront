use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use http::Request;
use http_body_util::{BodyExt, Full};
use proptest::prelude::*;
use prost::Message;
use serde_json::{Value, json};

use super::*;
use crate::descriptor::{DescriptorConfig, DescriptorLimiter};
use crate::service::proto::envoy::service::ratelimit::v3::RateLimitResponse;
use crate::service::rls::SHOULD_RATE_LIMIT;
use crate::service::{DecisionServer, ServiceOptions};

/// A Unix time on a day boundary, so every window starts there.
const T: u64 = 1_700_006_400;

const CONFIG: &str = "domain: api
descriptors:
  - key: ip
    rate_limit: {unit: minute, requests_per_unit: 2, name: per_ip}
  - key: user
    rate_limit: {unit: hour, requests_per_unit: 3}
  - key: health
  - key: free
    rate_limit: {unlimited: true}
  - key: watch
    shadow_mode: true
    rate_limit: {unit: minute, requests_per_unit: 1}
  - key: backend
    value: a
    quota_mode: true
    rate_limit: {unit: minute, requests_per_unit: 1}
  - key: backend
    value: b
    quota_mode: true
    rate_limit: {unit: hour, requests_per_unit: 1}
  - key: backend
    value: c
    quota_mode: true
    rate_limit: {unit: day, requests_per_unit: 5}
";

/// The API over `CONFIG`, its clock at `now`.
fn api_at(now: &Arc<AtomicU64>) -> HttpApi {
    let cfg = DescriptorConfig::load(&[("api.yaml", CONFIG)], false).unwrap();
    let now = now.clone();
    HttpApi::new(
        RateLimitService::new(Arc::new(DescriptorLimiter::new(cfg, 1 << 12)))
            .with_clock(move || now.load(Ordering::Relaxed)),
    )
}

fn api() -> HttpApi {
    api_at(&Arc::new(AtomicU64::new(T + 23)))
}

fn post(path: &str, body: &str) -> Request<Bytes> {
    Request::post(path)
        .header("content-type", "application/json")
        .body(Bytes::from(body.to_owned()))
        .unwrap()
}

fn body_json(r: Response<Body>) -> Value {
    let bytes = futures_block(r.into_body().collect()).unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap()
}

/// Runs a future that never waits, as every body here is whole.
fn futures_block<F: std::future::Future>(f: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap()
        .block_on(f)
}

/// The answer to `body` at `path`: status, outcome and JSON.
fn ask(api: &HttpApi, path: &str, body: &str) -> (StatusCode, Outcome, Value) {
    let a = api.answer(&post(path, body));
    assert_eq!(
        a.response.headers()[header::CONTENT_TYPE],
        "application/json"
    );
    (a.response.status(), a.outcome, body_json(a.response))
}

fn decide(api: &HttpApi, body: Value) -> Value {
    let (status, _, v) = ask(api, DECIDE_PATH, &body.to_string());
    assert_eq!(status, StatusCode::OK, "{v}");
    v
}

fn one(key: &str, value: &str) -> Value {
    json!({"domain": "api", "descriptors": [{"entries": [{"key": key, "value": value}]}]})
}

#[test]
fn a_decision_counts_down_to_over_the_limit() {
    let api = api();
    let first = decide(&api, one("ip", "203.0.113.7"));
    assert_eq!(
        first,
        json!({
            "allow": true, "remaining": 1, "reset": 37, "retry_after": 0,
            "descriptors": [{
                "allow": true, "remaining": 1, "reset": 37,
                "limit": {"name": "per_ip", "requests_per_unit": 2, "unit": "minute", "unit_multiplier": 1}
            }]
        })
    );
    let second = decide(&api, one("ip", "203.0.113.7"));
    assert_eq!(
        (second["allow"].clone(), second["remaining"].clone()),
        (json!(true), json!(0))
    );
    let third = decide(&api, one("ip", "203.0.113.7"));
    assert_eq!(third["allow"], false);
    assert_eq!(third["remaining"], 0);
    assert_eq!(third["reset"], 37);
    assert_eq!(third["retry_after"], 37);
    assert_eq!(third["descriptors"][0]["allow"], false);
    // Another address has its own counter.
    assert_eq!(decide(&api, one("ip", "198.51.100.1"))["remaining"], 1);
}

#[test]
fn the_window_ending_lets_the_request_pass_after_retry_after() {
    let now = Arc::new(AtomicU64::new(T + 50));
    let api = api_at(&now);
    for _ in 0..2 {
        decide(&api, one("ip", "x"));
    }
    let refused = decide(&api, one("ip", "x"));
    let wait = refused["retry_after"].as_u64().unwrap();
    assert_eq!(wait, 10);
    now.fetch_add(wait - 1, Ordering::Relaxed);
    assert_eq!(decide(&api, one("ip", "x"))["allow"], false);
    now.fetch_add(1, Ordering::Relaxed);
    let passed = decide(&api, one("ip", "x"));
    assert_eq!(passed["allow"], true);
    assert_eq!(passed["remaining"], 1);
    assert_eq!(passed["reset"], 60);
}

#[test]
fn hits_count_from_the_descriptor_then_the_request_and_zero_only_checks() {
    let api = api();
    let user = |hits: Value, own: Option<u64>| {
        let mut d = json!({"entries": [{"key": "user", "value": "u1"}]});
        if let Some(h) = own {
            d["hits"] = json!(h);
        }
        let mut r = json!({"domain": "api", "descriptors": [d]});
        if !hits.is_null() {
            r["hits"] = hits;
        }
        r
    };
    // Default 1.
    assert_eq!(decide(&api, user(Value::Null, None))["remaining"], 2);
    // Zero checks without counting, at the request or the descriptor.
    assert_eq!(decide(&api, user(json!(0), None))["remaining"], 2);
    assert_eq!(decide(&api, user(json!(5), Some(0)))["remaining"], 2);
    // The descriptor's own hits win over the request's.
    assert_eq!(decide(&api, user(json!(0), Some(2)))["remaining"], 0);
    let over = decide(&api, user(json!(1), None));
    assert_eq!(over["allow"], false);
    // An hour window, 23 seconds in.
    assert_eq!(over["retry_after"], 3600 - 23);
    // Given back, never below zero.
    let back = json!({"domain": "api", "descriptors": [
        {"entries": [{"key": "user", "value": "u1"}], "hits": 100, "negative_hits": true}]});
    let r = decide(&api, back);
    assert_eq!(r["allow"], true);
    assert_eq!(r["remaining"], 3);
}

#[test]
fn a_request_may_bring_its_own_limit() {
    let api = api();
    let req = |unit: &str, mult: Value| {
        let mut limit = json!({"requests_per_unit": 1, "unit": unit});
        if !mult.is_null() {
            limit["unit_multiplier"] = mult;
        }
        json!({"domain": "api", "descriptors": [
            {"entries": [{"key": "anything", "value": "v"}], "limit": limit}]})
    };
    let r = decide(&api, req("second", json!(10)));
    assert_eq!(
        r["descriptors"][0]["limit"],
        json!({"requests_per_unit": 1, "unit": "second", "unit_multiplier": 10})
    );
    // 23 seconds into the day: the ten-second window ends at 30.
    assert_eq!(r["reset"], 7);
    let r = decide(&api, req("second", json!(10)));
    assert_eq!(
        (r["allow"].clone(), r["retry_after"].clone()),
        (json!(false), json!(7))
    );
    for unit in ["minute", "hour", "day", "month", "year"] {
        let r = decide(&api, req(unit, Value::Null));
        assert_eq!(r["descriptors"][0]["limit"]["unit"], unit);
        assert_eq!(r["descriptors"][0]["limit"]["unit_multiplier"], 1);
    }
    // A multiplier of 0 is 1.
    let r = decide(&api, req("minute", json!(0)));
    assert_eq!(r["descriptors"][0]["limit"]["unit_multiplier"], 1);
}

#[test]
fn unlimited_and_unmatched_descriptors_report_no_limit() {
    let api = api();
    let r = decide(
        &api,
        json!({"domain": "api", "descriptors": [
            {"entries": [{"key": "health", "value": "x"}]},
            {"entries": [{"key": "free", "value": "x"}]},
            {"entries": [{"key": "nothing", "value": "x"}]},
            {"entries": []}]}),
    );
    let none = json!({"allow": true, "remaining": null, "reset": null, "limit": null});
    assert_eq!(
        r,
        json!({"allow": true, "remaining": null, "reset": null, "retry_after": 0,
               "descriptors": [none, none, none, none]})
    );
}

#[test]
fn the_closest_descriptor_is_reported_and_retry_waits_for_every_window() {
    let api = api();
    let both = json!({"domain": "api", "descriptors": [
        {"entries": [{"key": "user", "value": "u2"}]},
        {"entries": [{"key": "ip", "value": "i2"}]}]});
    // user has 2 left of 3, ip 1 of 2: ip is closest.
    let r = decide(&api, both.clone());
    assert_eq!(
        (r["remaining"].clone(), r["reset"].clone()),
        (json!(1), json!(37))
    );
    decide(&api, both.clone());
    // ip is over (minute) and user at 0 (hour), so the last over wins.
    let r = decide(&api, both.clone());
    assert_eq!(r["allow"], false);
    assert_eq!(
        (r["remaining"].clone(), r["reset"].clone()),
        (json!(0), json!(37))
    );
    assert_eq!(r["retry_after"], 37);
    // Now both are over: the hour window decides when a retry passes.
    let r = decide(&api, both);
    assert_eq!(r["descriptors"][0]["allow"], false);
    assert_eq!(r["descriptors"][1]["allow"], false);
    assert_eq!(r["reset"], 37);
    assert_eq!(r["retry_after"], 3600 - 23);
}

#[test]
fn quota_groups_refuse_only_when_all_are_spent_and_retry_at_the_first_to_recover() {
    let api = api();
    let req = json!({"domain": "api", "descriptors": [
        {"entries": [{"key": "backend", "value": "a"}]},
        {"entries": [{"key": "backend", "value": "b"}]}]});
    assert_eq!(decide(&api, req.clone())["allow"], true);
    // Both spent: a's minute ends first.
    let r = decide(&api, req.clone());
    assert_eq!(r["allow"], false);
    assert_eq!(r["retry_after"], 37);
    // With one group still open, the request passes.
    let only_a = json!({"domain": "api", "descriptors": [
        {"entries": [{"key": "backend", "value": "a"}]},
        {"entries": [{"key": "backend", "value": "c"}]}]});
    let r = decide(&api, only_a);
    assert_eq!(r["allow"], true);
    assert_eq!(r["descriptors"][0]["allow"], false);
    assert_eq!(r["retry_after"], 0);
    // A spent group and an over-limit descriptor outside groups: the
    // latter's window too.
    let mixed = json!({"domain": "api", "descriptors": [
        {"entries": [{"key": "backend", "value": "b"}]},
        {"entries": [{"key": "ip", "value": "q"}]}]});
    for _ in 0..2 {
        decide(&api, mixed.clone());
    }
    let r = decide(&api, mixed);
    assert_eq!(r["allow"], false);
    assert_eq!(r["retry_after"], 3600 - 23);
}

#[test]
fn shadow_mode_allows_but_says_which_descriptors_are_over() {
    let api = api();
    decide(&api, one("watch", "w"));
    let r = decide(&api, one("watch", "w"));
    // A shadow-mode descriptor is counted but never over.
    assert_eq!(r["allow"], true);
    assert_eq!(r["remaining"], 0);

    let now = Arc::new(AtomicU64::new(T + 23));
    let cfg = DescriptorConfig::load(&[("api.yaml", CONFIG)], false).unwrap();
    let shadow = HttpApi::new(
        RateLimitService::new(Arc::new(DescriptorLimiter::new(cfg, 1 << 12)))
            .with_clock(move || now.load(Ordering::Relaxed))
            .with_global_shadow_mode(true),
    );
    for _ in 0..2 {
        decide(&shadow, one("ip", "s"));
    }
    let r = decide(&shadow, one("ip", "s"));
    assert_eq!(r["allow"], true);
    assert_eq!(r["retry_after"], 0);
    assert_eq!(r["descriptors"][0]["allow"], false);
    let (_, outcome, _) = ask(&shadow, DECIDE_PATH, &one("ip", "s").to_string());
    assert_eq!(outcome, Outcome::Ok);
}

#[test]
fn bodies_are_checked_before_anything_is_counted() {
    let api = api();
    let cases: &[(&str, &str)] = &[
        ("", "EOF while parsing"),
        ("{", "EOF while parsing"),
        // serde reads a struct from an array of its fields in order too.
        ("[]", "invalid length 0, expected struct DecideRequest"),
        (r#"{"descriptors": []}"#, "missing field `domain`"),
        (r#"{"domain": "api"}"#, "missing field `descriptors`"),
        (
            r#"{"domain": "api", "descriptors": [], "extra": 1}"#,
            "unknown field `extra`",
        ),
        (
            r#"{"domain": 7, "descriptors": []}"#,
            "invalid type: integer `7`, expected a string",
        ),
        (
            r#"{"domain": "api", "descriptors": [{"entries": [{"key": "ip"}]}]}"#,
            "missing field `value`",
        ),
        (
            r#"{"domain": "api", "descriptors": [{"entries": [], "hits": -1}]}"#,
            "invalid value: integer `-1`",
        ),
        (
            r#"{"domain": "api", "descriptors": [{"entries": [], "limit": {"requests_per_unit": 1, "unit": "week"}}]}"#,
            "unknown variant `week`",
        ),
        (
            r#"{"domain": "api", "descriptors": [{"entries": [], "limit": {"requests_per_unit": 4294967296, "unit": "second"}}]}"#,
            "invalid value: integer `4294967296`",
        ),
        (
            r#"{"domain": "api", "descriptors": [{"entries": [], "negative_hits": "yes"}]}"#,
            "invalid type: string \"yes\", expected a boolean",
        ),
    ];
    for (body, message) in cases {
        let (status, outcome, v) = ask(&api, DECIDE_PATH, body);
        assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
        assert_eq!(outcome, Outcome::Invalid);
        let e = v["error"].as_str().unwrap();
        assert!(e.starts_with("invalid body: "), "{e}");
        assert!(e.contains(message), "{body}: {e}");
        assert_eq!(v.as_object().unwrap().len(), 1);
    }
    // The service's own checks, in its words.
    for (body, message) in [
        (
            json!({"domain": "", "descriptors": [{"entries": []}]}),
            "rate limit domain must not be empty",
        ),
        (
            json!({"domain": "api", "descriptors": []}),
            "rate limit descriptor list must not be empty",
        ),
    ] {
        let (status, outcome, v) = ask(&api, DECIDE_PATH, &body.to_string());
        assert_eq!(
            (status, outcome),
            (StatusCode::BAD_REQUEST, Outcome::Invalid)
        );
        assert_eq!(v, json!({"error": message}));
    }
    // Nothing above counted.
    assert_eq!(decide(&api, one("ip", "fresh"))["remaining"], 1);
}

#[test]
fn methods_paths_and_content_types_are_checked() {
    let api = api();
    let body = one("ip", "m").to_string();
    let a = api.answer(&Request::get(DECIDE_PATH).body(Bytes::new()).unwrap());
    assert_eq!(a.response.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(a.response.headers()[header::ALLOW], "POST");
    assert_eq!(a.outcome, Outcome::Invalid);
    assert_eq!(
        body_json(a.response),
        json!({"error": "/v1/decide takes POST, not GET"})
    );
    let a = api.answer(&Request::put(BATCH_PATH).body(Bytes::new()).unwrap());
    assert_eq!(a.response.status(), StatusCode::METHOD_NOT_ALLOWED);

    for path in ["/v1/", "/v1/decide/", "/v1/decidex", "/v1/decide/batch/x"] {
        let a = api.answer(&post(path, &body));
        assert_eq!(a.response.status(), StatusCode::NOT_FOUND, "{path}");
        assert_eq!(a.outcome, Outcome::Invalid);
        assert_eq!(
            body_json(a.response)["error"],
            format!("no decision API at {path}; use POST /v1/decide or /v1/decide/batch")
        );
    }

    let with = |ct: Option<&str>| {
        let mut r = Request::post(DECIDE_PATH);
        if let Some(ct) = ct {
            r = r.header("content-type", ct);
        }
        api.answer(&r.body(Bytes::from(body.clone())).unwrap())
            .response
            .status()
    };
    for ok in [
        None,
        Some("application/json"),
        Some("application/json; charset=utf-8"),
        Some("Application/JSON"),
        Some("application/vnd.api+json"),
        Some(" application/merge+JSON ;x=y"),
    ] {
        assert_eq!(with(ok), StatusCode::OK, "{ok:?}");
    }
    for bad in [
        "text/plain",
        "application/x-www-form-urlencoded",
        "application/jsonx",
        "application/+json",
        "json",
        "text/json",
    ] {
        assert_eq!(with(Some(bad)), StatusCode::UNSUPPORTED_MEDIA_TYPE, "{bad}");
    }
    let a = api.answer(
        &Request::post(DECIDE_PATH)
            .header(
                "content-type",
                HeaderValue::from_bytes(b"application/\xffjson").unwrap(),
            )
            .body(Bytes::from(body.clone()))
            .unwrap(),
    );
    assert_eq!(a.response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(
        body_json(a.response),
        json!({"error": "the body must be JSON (content-type: application/json)"})
    );
}

#[test]
fn a_batch_answers_each_request_in_order() {
    let api = api();
    let batch = json!({"requests": [
        one("ip", "b"),
        {"domain": "", "descriptors": [{"entries": []}]},
        one("ip", "b"),
        one("ip", "b"),
        one("health", "x"),
    ]});
    let (status, outcome, v) = ask(&api, BATCH_PATH, &batch.to_string());
    assert_eq!((status, outcome), (StatusCode::OK, Outcome::OverLimit));
    let results = v["results"].as_array().unwrap();
    assert_eq!(results.len(), 5);
    assert_eq!(results[0]["remaining"], 1);
    assert_eq!(
        results[1],
        json!({"error": "rate limit domain must not be empty"})
    );
    assert_eq!(results[2]["remaining"], 0);
    assert_eq!(results[3]["allow"], false);
    assert_eq!(results[3]["retry_after"], 37);
    assert_eq!(results[4]["allow"], true);

    // All allowed.
    let (_, outcome, v) = ask(
        &api,
        BATCH_PATH,
        &json!({"requests": [one("ip", "c")]}).to_string(),
    );
    assert_eq!(outcome, Outcome::Ok);
    assert_eq!(v["results"][0]["allow"], true);
    // Empty.
    let (status, outcome, v) = ask(&api, BATCH_PATH, r#"{"requests": []}"#);
    assert_eq!(
        (status, outcome, v),
        (StatusCode::OK, Outcome::Ok, json!({"results": []}))
    );
    // Nothing decided.
    let (status, outcome, _) = ask(
        &api,
        BATCH_PATH,
        &json!({"requests": [{"domain": "api", "descriptors": []}]}).to_string(),
    );
    assert_eq!((status, outcome), (StatusCode::OK, Outcome::Invalid));
    // One malformed request fails the whole batch, and none is counted.
    let (status, outcome, v) = ask(
        &api,
        BATCH_PATH,
        &json!({"requests": [one("ip", "d"), {"domain": "api"}]}).to_string(),
    );
    assert_eq!(
        (status, outcome),
        (StatusCode::BAD_REQUEST, Outcome::Invalid)
    );
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .contains("missing field `descriptors`")
    );
    assert_eq!(decide(&api, one("ip", "d"))["remaining"], 1);
    // A single request is not a batch.
    let (status, _, v) = ask(&api, BATCH_PATH, &one("ip", "e").to_string());
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        v["error"]
            .as_str()
            .unwrap()
            .starts_with("invalid body: unknown field `")
    );
}

#[test]
fn batches_are_bounded() {
    let small = api().with_max_batch(2);
    let three = json!({"requests": [one("ip", "a"), one("ip", "b"), one("ip", "c")]});
    let (status, outcome, v) = ask(&small, BATCH_PATH, &three.to_string());
    assert_eq!(
        (status, outcome),
        (StatusCode::BAD_REQUEST, Outcome::Invalid)
    );
    assert_eq!(
        v,
        json!({"error": "a batch may carry at most 2 requests, not 3"})
    );
    // Not counted.
    assert_eq!(decide(&small, one("ip", "a"))["remaining"], 1);
    let two = json!({"requests": [one("ip", "a"), one("ip", "b")]});
    assert_eq!(ask(&small, BATCH_PATH, &two.to_string()).0, StatusCode::OK);
    assert_eq!(api().max_batch, DEFAULT_MAX_BATCH);
}

#[test]
fn the_typed_api_matches_the_wire() {
    let api = api();
    let req: DecideRequest = serde_json::from_value(one("ip", "t")).unwrap();
    let d = api.decide(req.clone()).unwrap();
    assert!(d.allow);
    assert_eq!(d.remaining, Some(1));
    assert_eq!(
        d.descriptors[0].limit,
        Some(AppliedLimit {
            name: Some("per_ip".into()),
            requests_per_unit: 2,
            unit: "minute",
            unit_multiplier: 1,
        })
    );
    let batch = api.decide_batch(BatchRequest {
        requests: vec![
            req.clone(),
            DecideRequest {
                domain: String::new(),
                ..req
            },
        ],
    });
    assert!(matches!(&batch.results[0], BatchResult::Decision(d) if d.remaining == Some(0)));
    assert!(matches!(&batch.results[1], BatchResult::Error { .. }));
    assert!(format!("{api:?}").contains("HttpApi"));
    assert_eq!(api.service().limiter().config().domains().count(), 1);
    assert_eq!(unit_name(99), "unknown");
    assert_eq!(unit_name(0), "unknown");
    assert_eq!(unit_name(5), "month");
    assert_eq!(unit_name(7), "week");
}

/// The front end on the shared listener, beside the gRPC service: one
/// engine, one set of counters, its own metrics.
#[tokio::test]
async fn served_beside_rls_on_the_shared_listener() {
    let now = Arc::new(AtomicU64::new(T + 23));
    let api = api_at(&now);
    let server = DecisionServer::new(ServiceOptions::default())
        .with_frontend(api.service().clone())
        .with_frontend(api);

    let call = |body: String| {
        Request::post(DECIDE_PATH)
            .header("content-type", "application/json")
            .body(Full::new(Bytes::from(body)))
            .unwrap()
    };
    let r = server.handle(call(one("ip", "s").to_string())).await;
    assert_eq!(r.status(), StatusCode::OK);
    let v: Value =
        serde_json::from_slice(&r.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(v["remaining"], 1);

    // The same counter through gRPC.
    let grpc = RateLimitRequest {
        domain: "api".into(),
        descriptors: vec![RateLimitDescriptor {
            entries: vec![ProtoEntry {
                key: "ip".into(),
                value: "s".into(),
            }],
            ..RateLimitDescriptor::default()
        }],
        hits_addend: 0,
    };
    let payload = grpc.encode_to_vec();
    let mut framed = vec![0];
    framed.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_be_bytes());
    framed.extend_from_slice(&payload);
    let r = server
        .handle(
            Request::post(SHOULD_RATE_LIMIT)
                .header("content-type", "application/grpc")
                .body(Full::new(Bytes::from(framed)))
                .unwrap(),
        )
        .await;
    let body = r.into_body().collect().await.unwrap().to_bytes();
    let answer = RateLimitResponse::decode(&body[5..]).unwrap();
    assert_eq!(answer.statuses[0].limit_remaining, 0);

    let r = server.handle(call(one("ip", "s").to_string())).await;
    let v: Value =
        serde_json::from_slice(&r.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(v["allow"], false);
    let r = server.handle(call("{".into())).await;
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);

    let metrics: HashMap<String, f64> = server
        .registry()
        .render()
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let (k, v) = l.rsplit_once(' ').unwrap();
            (k.to_owned(), v.parse().unwrap())
        })
        .collect();
    let count = |frontend: &str, outcome: &str| {
        metrics[&format!(
            "edgefront_decision_requests_total{{frontend=\"{frontend}\",outcome=\"{outcome}\"}}"
        )]
    };
    assert_eq!(count("http", "ok"), 1.0);
    assert_eq!(count("http", "over_limit"), 1.0);
    assert_eq!(count("http", "invalid"), 1.0);
    assert_eq!(count("rls", "ok"), 1.0);
    assert_eq!(
        metrics["edgefront_decision_duration_seconds_count{frontend=\"http\"}"],
        3.0
    );
}

#[tokio::test]
async fn the_boxed_call_answers_as_answer_now_does() {
    let api = api();
    let a = Frontend::call(&api, post(DECIDE_PATH, &one("ip", "f").to_string())).await;
    assert_eq!(a.outcome, Outcome::Ok);
    let now = api
        .answer_now(&post(DECIDE_PATH, &one("ip", "f").to_string()))
        .unwrap();
    assert_eq!(now.outcome, Outcome::Ok);
    assert_eq!(api.name(), "http");
    assert_eq!(api.path_prefix(), PATH_PREFIX);
    assert_eq!(api.protocol(), Protocol::Http);
}

proptest! {
    /// Any body gets a JSON answer, never a panic.
    #[test]
    fn any_body_is_answered_with_json(body in proptest::collection::vec(any::<u8>(), 0..256), batch in any::<bool>()) {
        let api = api();
        let path = if batch { BATCH_PATH } else { DECIDE_PATH };
        let a = api.answer(&Request::post(path).body(Bytes::from(body)).unwrap());
        let status = a.response.status();
        prop_assert!(status == StatusCode::OK || status == StatusCode::BAD_REQUEST);
        let v = body_json(a.response);
        prop_assert!(v.is_object());
    }

    /// Any well-formed request over random descriptors is decided, and
    /// `retry_after` is set exactly when the request is refused.
    #[test]
    fn retry_after_is_set_exactly_when_refused(
        picks in proptest::collection::vec((0usize..6, 0u64..4), 1..6),
        rounds in 1usize..5,
    ) {
        let api = api();
        let keys = [("ip", "p"), ("user", "p"), ("backend", "a"), ("backend", "b"), ("watch", "p"), ("free", "p")];
        let descriptors: Vec<Value> = picks
            .iter()
            .map(|&(k, hits)| json!({"entries": [{"key": keys[k].0, "value": keys[k].1}], "hits": hits}))
            .collect();
        let req = json!({"domain": "api", "descriptors": descriptors});
        for _ in 0..rounds {
            let v = decide(&api, req.clone());
            let allow = v["allow"].as_bool().unwrap();
            let retry = v["retry_after"].as_u64().unwrap();
            prop_assert_eq!(allow, retry == 0, "{}", v);
            prop_assert!(retry <= 3600);
            if !allow {
                prop_assert!(v["descriptors"].as_array().unwrap().iter().any(|d| d["allow"] == false));
            }
        }
    }
}
