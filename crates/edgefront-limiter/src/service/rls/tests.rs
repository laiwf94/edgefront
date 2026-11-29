use super::*;
use crate::descriptor::DescriptorConfig;
use crate::service::proto::envoy::extensions::common::ratelimit::v3::{
    RateLimitDescriptor, rate_limit_descriptor,
};

const BASIC: &str = include_str!("../../../tests/data/envoy_ratelimit/basic_config.yaml");

/// A Unix time on a day boundary, so every window starts here.
const T: u64 = 1_700_006_400;

fn service(yaml: &str) -> RateLimitService {
    let cfg = DescriptorConfig::load(&[("c.yaml", yaml)], false).unwrap();
    RateLimitService::new(Arc::new(DescriptorLimiter::new(cfg, 1 << 16)))
}

fn desc(entries: &[(&str, &str)]) -> RateLimitDescriptor {
    RateLimitDescriptor {
        entries: entries
            .iter()
            .map(|(k, v)| rate_limit_descriptor::Entry {
                key: (*k).to_owned(),
                value: (*v).to_owned(),
            })
            .collect(),
        ..RateLimitDescriptor::default()
    }
}

fn request(domain: &str, descriptors: Vec<RateLimitDescriptor>) -> RateLimitRequest {
    RateLimitRequest {
        domain: domain.to_owned(),
        descriptors,
        hits_addend: 0,
    }
}

fn ok(code: i32) -> bool {
    code == i32::from(Code::Ok)
}

fn over(code: i32) -> bool {
    code == i32::from(Code::OverLimit)
}

fn secs(st: &DescriptorStatus) -> Option<i64> {
    st.duration_until_reset.as_ref().map(|d| {
        assert_eq!(d.nanos, 0);
        d.seconds
    })
}

#[test]
fn requests_without_a_domain_or_descriptors_are_refused() {
    let s = service(BASIC);
    let e = s
        .decide_at(&request("", vec![desc(&[("key1", "value1")])]), T)
        .unwrap_err();
    assert_eq!(e.code(), tonic::Code::InvalidArgument);
    assert_eq!(e.message(), "rate limit domain must not be empty");
    let e = s.decide_at(&request("test-domain", vec![]), T).unwrap_err();
    assert_eq!(e.code(), tonic::Code::InvalidArgument);
    assert_eq!(e.message(), "rate limit descriptor list must not be empty");
}

#[test]
fn statuses_carry_the_limit_what_remains_and_the_reset() {
    let s = service(BASIC);
    let d = || desc(&[("key1", "value1"), ("subkey1", "a")]);
    for n in 1..=5u32 {
        let r = s.decide_at(&request("test-domain", vec![d()]), T).unwrap();
        assert!(ok(r.overall_code), "{n}");
        let st = &r.statuses[0];
        assert!(ok(st.code));
        assert_eq!(
            st.current_limit,
            Some(RateLimit {
                name: String::new(),
                requests_per_unit: 5,
                unit: rate_limit::Unit::Second.into(),
                unit_multiplier: None,
            })
        );
        assert_eq!(st.limit_remaining, 5 - n);
        assert_eq!(secs(st), Some(1));
        assert!(st.quota.is_none());
        assert!(r.response_headers_to_add.is_empty());
    }
    let r = s.decide_at(&request("test-domain", vec![d()]), T).unwrap();
    assert!(over(r.overall_code) && over(r.statuses[0].code));
    assert_eq!(r.statuses[0].limit_remaining, 0);
    // A named monthly limit, 15 s into its 30-day window.
    let r = s
        .decide_at(
            &request("test-domain", vec![desc(&[("key8", "x")])]),
            T + 15,
        )
        .unwrap();
    let st = &r.statuses[0];
    let limit = st.current_limit.as_ref().unwrap();
    assert_eq!(limit.name, "key8_rate_limit");
    assert_eq!(limit.unit, i32::from(rate_limit::Unit::Month));
    let month = 30 * 86_400;
    assert_eq!(
        secs(st),
        Some(i64::try_from(month - (T + 15) % month).unwrap())
    );
    assert_eq!(st.limit_remaining, 199);
    // Every unit has its own enum value in the response.
    for (unit, want) in [
        (Unit::Second, rate_limit::Unit::Second),
        (Unit::Minute, rate_limit::Unit::Minute),
        (Unit::Hour, rate_limit::Unit::Hour),
        (Unit::Day, rate_limit::Unit::Day),
        (Unit::Week, rate_limit::Unit::Week),
        (Unit::Month, rate_limit::Unit::Month),
        (Unit::Year, rate_limit::Unit::Year),
    ] {
        assert_eq!(response_unit(unit), want);
    }
}

#[test]
fn unmatched_and_unlimited_descriptors_are_ok_with_no_limit() {
    let s = service(BASIC);
    let r = s
        .decide_at(
            &request(
                "test-domain",
                vec![
                    desc(&[("nope", "x")]),
                    desc(&[("key6", "x")]),
                    desc(&[("key2", "value3")]),
                ],
            ),
            T,
        )
        .unwrap();
    assert!(ok(r.overall_code));
    let none = DescriptorStatus {
        code: Code::Ok.into(),
        ..DescriptorStatus::default()
    };
    assert_eq!(r.statuses[0], none);
    assert_eq!(
        r.statuses[1],
        DescriptorStatus {
            code: Code::Ok.into(),
            limit_remaining: u32::MAX,
            ..DescriptorStatus::default()
        }
    );
    // Listed with no limit: whitelisted.
    assert_eq!(r.statuses[2], none);
    // An unknown domain limits nothing.
    let r = s
        .decide_at(&request("other", vec![desc(&[("key2", "x")])]), T)
        .unwrap();
    assert_eq!(r.statuses, [none]);
}

#[test]
fn hits_come_from_the_descriptor_then_the_request() {
    let s = service(BASIC);
    // key3: 1 an hour.
    let mut req = request("test-domain", vec![desc(&[("key3", "a")])]);
    req.hits_addend = 2;
    let r = s.decide_at(&req, T).unwrap();
    assert!(over(r.overall_code), "2 hits pass a limit of 1");
    // key2: 20 a minute. The descriptor's own hits win over the request's.
    let mut d = desc(&[("key2", "h")]);
    d.hits_addend = Some(protobuf::UInt64Value { value: 15 });
    let mut req = request("test-domain", vec![d.clone()]);
    req.hits_addend = 100;
    assert_eq!(s.decide_at(&req, T).unwrap().statuses[0].limit_remaining, 5);
    // 0 checks without counting.
    d.hits_addend = Some(protobuf::UInt64Value { value: 0 });
    for _ in 0..3 {
        let r = s
            .decide_at(&request("test-domain", vec![d.clone()]), T)
            .unwrap();
        assert_eq!(r.statuses[0].limit_remaining, 5);
    }
    // Negative hits give budget back, never below an empty counter.
    d.hits_addend = Some(protobuf::UInt64Value { value: 10 });
    d.is_negative_hits = true;
    let r = s
        .decide_at(&request("test-domain", vec![d.clone()]), T)
        .unwrap();
    assert_eq!(r.statuses[0].limit_remaining, 15);
    d.hits_addend = Some(protobuf::UInt64Value { value: 1000 });
    let r = s
        .decide_at(&request("test-domain", vec![d.clone()]), T)
        .unwrap();
    assert_eq!(r.statuses[0].limit_remaining, 20);
    // With neither set, a request adds 1.
    let r = s
        .decide_at(&request("test-domain", vec![desc(&[("key2", "h")])]), T)
        .unwrap();
    assert_eq!(r.statuses[0].limit_remaining, 19);
}

#[test]
fn a_limit_override_replaces_the_configured_limit() {
    let s = service(
        "domain: d\ndescriptors:\n  - key: user\n    shadow_mode: true\n    rate_limit: {unit: second, requests_per_unit: 100, name: users}\n",
    );
    let with = |entries: &[(&str, &str)], rpu, unit: RateLimitUnit, mult: Option<u32>| {
        let mut d = desc(entries);
        d.limit = Some(rate_limit_descriptor::RateLimitOverride {
            requests_per_unit: rpu,
            unit: unit.into(),
            unit_multiplier: mult.map(|value| protobuf::UInt32Value { value }),
        });
        d
    };
    // On a descriptor the tree has no limit for: 2 per 10 s.
    let d = with(&[("ip", "1.2.3.4")], 2, RateLimitUnit::Second, Some(10));
    for _ in 0..2 {
        let r = s.decide_at(&request("d", vec![d.clone()]), T + 3).unwrap();
        assert!(ok(r.overall_code));
        let st = &r.statuses[0];
        assert_eq!(
            st.current_limit,
            Some(RateLimit {
                name: String::new(),
                requests_per_unit: 2,
                unit: rate_limit::Unit::Second.into(),
                unit_multiplier: Some(protobuf::UInt32Value { value: 10 }),
            })
        );
        assert_eq!(secs(st), Some(7));
    }
    assert!(over(
        s.decide_at(&request("d", vec![d.clone()]), T + 9)
            .unwrap()
            .overall_code
    ));
    assert!(ok(s
        .decide_at(&request("d", vec![d]), T + 10)
        .unwrap()
        .overall_code));
    // On one in shadow mode: the override is enforced.
    let d = with(&[("user", "u")], 1, RateLimitUnit::Minute, None);
    let r = s.decide_at(&request("d", vec![d.clone(), d]), T).unwrap();
    assert!(over(r.overall_code));
    assert!(ok(r.statuses[0].code) && over(r.statuses[1].code));
    assert_eq!(
        r.statuses[0]
            .current_limit
            .as_ref()
            .unwrap()
            .unit_multiplier,
        None,
        "a multiplier of 1 is not reported"
    );
    // A multiplier of 0 means 1.
    let d = with(&[("ip", "z")], 5, RateLimitUnit::Hour, Some(0));
    let r = s.decide_at(&request("d", vec![d]), T + 60).unwrap();
    assert_eq!(secs(&r.statuses[0]), Some(3600 - 60));
    for (n, unit) in [
        (1, Unit::Second),
        (2, Unit::Minute),
        (3, Unit::Hour),
        (4, Unit::Day),
        (5, Unit::Month),
        (6, Unit::Year),
    ] {
        assert_eq!(override_unit(n), Some(unit));
    }
    // An override with no unit cannot be counted.
    for bad in [0, 7, -1] {
        let mut d = with(&[("ip", "x")], 1, RateLimitUnit::Second, None);
        d.limit.as_mut().unwrap().unit = bad;
        let e = s
            .decide_at(&request("d", vec![desc(&[("ip", "y")]), d]), T)
            .unwrap_err();
        assert_eq!(e.code(), tonic::Code::InvalidArgument);
        assert_eq!(
            e.message(),
            format!("descriptor 1: limit override has no valid unit ({bad})")
        );
    }
}

#[test]
fn shadow_mode_stays_ok_and_replaced_limits_are_dropped() {
    let s = service(
        "domain: d\ndescriptors:\n  - key: path\n    value: /login\n    shadow_mode: true\n    rate_limit: {unit: minute, requests_per_unit: 1, name: login}\n  - key: user\n    rate_limit: {unit: minute, requests_per_unit: 3, replaces: [{name: login}]}\n",
    );
    let login = || desc(&[("path", "/login")]);
    for _ in 0..3 {
        let r = s.decide_at(&request("d", vec![login()]), T).unwrap();
        assert!(ok(r.overall_code) && ok(r.statuses[0].code));
        assert_eq!(r.statuses[0].limit_remaining, 0);
        assert!(r.statuses[0].current_limit.is_some());
    }
    let r = s
        .decide_at(&request("d", vec![login(), desc(&[("user", "u")])]), T)
        .unwrap();
    assert!(r.statuses[0].current_limit.is_none(), "replaced");
    assert_eq!(r.statuses[1].limit_remaining, 2);
}

#[test]
fn an_unlimited_limit_is_never_replaced_but_replaces_others() {
    let s = service(
        "domain: d\ndescriptors:\n  - key: a\n    rate_limit: {unlimited: true, name: free, replaces: [{name: paid}]}\n  - key: b\n    rate_limit: {unit: minute, requests_per_unit: 5, name: paid, replaces: [{name: free}]}\n",
    );
    let r = s
        .decide_at(
            &request("d", vec![desc(&[("a", "1")]), desc(&[("b", "1")])]),
            T,
        )
        .unwrap();
    // The service sets an unlimited limit aside before it replaces, so
    // free stays unlimited while it still replaces paid.
    assert!(ok(r.statuses[0].code));
    assert_eq!(r.statuses[0].limit_remaining, u32::MAX);
    assert!(r.statuses[0].current_limit.is_none());
    assert!(ok(r.statuses[1].code));
    assert!(r.statuses[1].current_limit.is_none(), "paid is replaced");
    assert_eq!(r.statuses[1].limit_remaining, 0);
}

#[test]
fn response_headers_describe_the_descriptor_closest_to_its_limit() {
    let cfg = "domain: d\ndescriptors:\n  - key: a\n    rate_limit: {unit: minute, requests_per_unit: 10}\n  - key: b\n    rate_limit: {unit: hour, requests_per_unit: 3}\n  - key: c\n    rate_limit: {unit: second, requests_per_unit: 1}\n  - key: u\n    rate_limit: {unlimited: true}\n";
    let s = service(cfg).with_response_headers(ResponseHeaders::default());
    let t = T + 30;
    let pairs = |r: &RateLimitResponse| {
        r.response_headers_to_add
            .iter()
            .map(|h| {
                assert!(h.raw_value.is_empty());
                (h.key.clone(), h.value.clone())
            })
            .collect::<Vec<_>>()
    };
    let want = |limit: &str, remaining: &str, reset: &str| {
        vec![
            ("RateLimit-Limit".to_owned(), limit.to_owned()),
            ("RateLimit-Remaining".to_owned(), remaining.to_owned()),
            ("RateLimit-Reset".to_owned(), reset.to_owned()),
        ]
    };
    // b has the least left: 2 of 3, for the rest of the hour.
    let r = s
        .decide_at(
            &request(
                "d",
                vec![
                    desc(&[("u", "1")]),
                    desc(&[("a", "1")]),
                    desc(&[("b", "1")]),
                ],
            ),
            t,
        )
        .unwrap();
    assert_eq!(pairs(&r), want("3", "2", "3570"));
    // c goes over: it is reported however much the others have left.
    let r = s
        .decide_at(&request("d", vec![desc(&[("c", "1")]); 2]), t)
        .unwrap();
    assert!(over(r.overall_code));
    assert_eq!(pairs(&r), want("1", "0", "1"));
    let r = s
        .decide_at(
            &request("d", vec![desc(&[("c", "1")]), desc(&[("b", "2")])]),
            t,
        )
        .unwrap();
    assert_eq!(pairs(&r), want("1", "0", "1"));
    // Nothing limited: no headers.
    let r = s
        .decide_at(
            &request("d", vec![desc(&[("u", "1")]), desc(&[("z", "1")])]),
            t,
        )
        .unwrap();
    assert!(r.response_headers_to_add.is_empty());
    // Names of the operator's choosing.
    let s = service(cfg).with_response_headers(ResponseHeaders {
        limit: "X-RateLimit-Limit".into(),
        remaining: "X-RateLimit-Remaining".into(),
        reset: "X-RateLimit-Reset".into(),
    });
    let r = s
        .decide_at(&request("d", vec![desc(&[("a", "1")])]), t)
        .unwrap();
    let keys: Vec<_> = pairs(&r).into_iter().map(|(k, _)| k).collect();
    assert_eq!(
        keys,
        [
            "X-RateLimit-Limit",
            "X-RateLimit-Remaining",
            "X-RateLimit-Reset"
        ]
    );
}

#[test]
fn limits_beyond_the_wire_types_are_clamped() {
    let s = service(
        "domain: d\ndescriptors:\n  - key: big\n    rate_limit: {unit: second, requests_per_unit: 10000000000}\n",
    );
    let r = s
        .decide_at(&request("d", vec![desc(&[("big", "1")])]), T)
        .unwrap();
    let st = &r.statuses[0];
    assert_eq!(
        st.current_limit.as_ref().unwrap().requests_per_unit,
        u32::MAX
    );
    assert_eq!(st.limit_remaining, u32::MAX);
}

#[test]
fn the_clock_decides_the_window() {
    let now = Arc::new(std::sync::atomic::AtomicU64::new(T));
    let clock = Arc::clone(&now);
    let s = service(BASIC).with_clock(move || clock.load(std::sync::atomic::Ordering::Relaxed));
    let req = request("test-domain", vec![desc(&[("key3", "c")])]);
    assert!(ok(s.decide(&req).unwrap().overall_code));
    assert!(over(s.decide(&req).unwrap().overall_code));
    now.store(T + 3600, std::sync::atomic::Ordering::Relaxed);
    assert!(ok(s.decide(&req).unwrap().overall_code));
    assert_eq!(s.limiter().config().domains().count(), 1);
    let dbg = format!("{s:?}");
    assert!(
        dbg.starts_with("RateLimitService {") && dbg.contains("headers: None"),
        "{dbg}"
    );
    // The system clock is Unix time.
    let sys = RateLimitService::new(Arc::clone(s.limiter()));
    let r = sys.decide(&req).unwrap();
    let left = secs(&r.statuses[0]).unwrap();
    assert!((1..=3600).contains(&left), "{left}");
    assert!(unix_now() > T);
}

#[test]
fn global_shadow_mode_answers_ok_but_keeps_the_statuses() {
    let yaml = "domain: d\ndescriptors:\n  - key: k\n    rate_limit: {unit: minute, requests_per_unit: 1}\n";
    let s = service(yaml).with_global_shadow_mode(true);
    let req = || request("d", vec![desc(&[("k", "v")])]);
    let r = s.decide_at(&req(), T).unwrap();
    assert!(ok(r.overall_code) && ok(r.statuses[0].code));
    let r = s.decide_at(&req(), T).unwrap();
    assert!(ok(r.overall_code), "global shadow mode is OK overall");
    assert!(over(r.statuses[0].code), "the status still says over");
    assert_eq!(r.statuses[0].limit_remaining, 0);
    // Off again, the same counter is over.
    let s = s.with_global_shadow_mode(false);
    assert!(over(s.decide_at(&req(), T).unwrap().overall_code));
}

/// A metadata value as compact JSON with sorted keys, to compare whole.
fn json(v: &protobuf::Value) -> String {
    match &v.kind {
        None => "?".to_owned(),
        Some(Kind::NullValue(_)) => "null".to_owned(),
        Some(Kind::BoolValue(b)) => b.to_string(),
        Some(Kind::NumberValue(n)) => n.to_string(),
        Some(Kind::StringValue(s)) => format!("{s:?}"),
        Some(Kind::ListValue(l)) => {
            let items: Vec<String> = l.values.iter().map(json).collect();
            format!("[{}]", items.join(","))
        }
        Some(Kind::StructValue(s)) => struct_json(s),
    }
}

fn struct_json(s: &protobuf::Struct) -> String {
    let mut keys: Vec<&String> = s.fields.keys().collect();
    keys.sort();
    let fields: Vec<String> = keys
        .into_iter()
        .map(|k| format!("{k:?}:{}", json(&s.fields[k])))
        .collect();
    format!("{{{}}}", fields.join(","))
}

/// The upstream example's two quota descriptors.
const QUOTA: &str = "domain: rl
descriptors:
  - key: service
    value: service_1
    quota_mode: true
    rate_limit:
      unit: minute
      requests_per_unit: 1
    metadata:
      service_with_quota:
        name: \"service_1\"
  - key: service
    value: service_2
    quota_mode: true
    rate_limit:
      unit: minute
      requests_per_unit: 2
    metadata:
      service_with_quota:
        name: \"service_2\"
  - key: plain
    rate_limit:
      unit: minute
      requests_per_unit: 1
";

fn services() -> RateLimitRequest {
    request(
        "rl",
        vec![
            desc(&[("service", "service_1")]),
            desc(&[("service", "service_2")]),
        ],
    )
}

fn chosen(r: &RateLimitResponse) -> String {
    let m = r.dynamic_metadata.as_ref().expect("dynamic metadata");
    m.fields
        .get("metadata")
        .map_or_else(|| "-".to_owned(), json)
}

#[test]
fn quota_groups_fail_over_until_every_group_is_spent() {
    // quota.sh: both buckets are debited, and only when both are spent is
    // the request refused.
    let s = service(QUOTA).with_response_dynamic_metadata(true);
    let codes = |r: &RateLimitResponse| {
        (
            ok(r.overall_code),
            r.statuses.iter().map(|st| ok(st.code)).collect::<Vec<_>>(),
        )
    };
    let r = s.decide_at(&services(), T).unwrap();
    assert_eq!(codes(&r), (true, vec![true, true]));
    assert_eq!(chosen(&r), r#"{"service_with_quota":{"name":"service_1"}}"#);
    let r = s.decide_at(&services(), T).unwrap();
    // service_1 is over and says so; service_2 still serves, and only its
    // metadata is returned.
    assert_eq!(codes(&r), (true, vec![false, true]));
    assert_eq!(chosen(&r), r#"{"service_with_quota":{"name":"service_2"}}"#);
    let r = s.decide_at(&services(), T).unwrap();
    assert_eq!(codes(&r), (false, vec![false, false]));
    assert_eq!(chosen(&r), "-");
    // The next window refreshes both.
    let r = s.decide_at(&services(), T + 60).unwrap();
    assert_eq!(codes(&r), (true, vec![true, true]));

    // A limit outside quota mode still refuses on its own.
    let s = service(QUOTA);
    let both = || {
        let mut r = services();
        r.descriptors.push(desc(&[("plain", "x")]));
        r
    };
    assert!(ok(s.decide_at(&both(), T).unwrap().overall_code));
    let r = s.decide_at(&both(), T).unwrap();
    assert!(over(r.overall_code), "plain is over, service_2 is not");
    assert!(ok(r.statuses[1].code));
    assert!(r.dynamic_metadata.is_none(), "off unless asked for");
}

#[test]
fn a_quota_group_is_its_backend_and_model_and_spent_when_any_bucket_is() {
    let cfg = "domain: ai
descriptors:
  - key: backend_name
    value: a
    quota_mode: true
    rate_limit: {unit: minute, requests_per_unit: 1}
    metadata: {pick: {backend: a}}
    descriptors:
      - key: model_name_override
        value: m
        quota_mode: true
        rate_limit: {unit: minute, requests_per_unit: 5}
        metadata: {pick: {backend: a, model: m}, tier: gold}
  - key: backend_name
    value: b
    quota_mode: true
    rate_limit: {unit: minute, requests_per_unit: 2}
    metadata: {pick: {backend: b}, tier: silver}
";
    let s = service(cfg).with_response_dynamic_metadata(true);
    let req = || {
        request(
            "ai",
            vec![
                desc(&[("backend_name", "a")]),
                desc(&[("backend_name", "a"), ("model_name_override", "m")]),
                desc(&[("backend_name", "a"), ("tenant", "t")]),
                desc(&[("backend_name", "b")]),
            ],
        )
    };
    let backends = |r: &RateLimitResponse| {
        r.dynamic_metadata
            .as_ref()
            .unwrap()
            .fields
            .get("passedBackends")
            .map_or_else(|| "-".to_owned(), json)
    };
    let r = s.decide_at(&req(), T).unwrap();
    assert!(ok(r.overall_code));
    // Three groups: a|, a|m and b|, each once; the tenant descriptor has
    // no limit and is no quota descriptor.
    assert_eq!(
        backends(&r),
        r#"[{"backend_name":"a","model_name_override":""},{"backend_name":"a","model_name_override":"m"},{"backend_name":"b","model_name_override":""}]"#
    );
    // Merged in order: the first value of a key stays, maps join.
    assert_eq!(
        chosen(&r),
        r#"{"pick":{"backend":"a","model":"m"},"tier":"gold"}"#
    );
    // a| is spent, so its descriptor is not offered, but the tenant one,
    // with no limit, passes and names backend a: as upstream, it is.
    let r = s.decide_at(&req(), T).unwrap();
    assert!(ok(r.overall_code));
    assert_eq!(
        backends(&r),
        r#"[{"backend_name":"a","model_name_override":"m"},{"backend_name":"a","model_name_override":""},{"backend_name":"b","model_name_override":""}]"#
    );
    assert_eq!(
        chosen(&r),
        r#"{"pick":{"backend":"a","model":"m"},"tier":"gold"}"#
    );
    // b| is spent too; a|m still has budget, so the request passes.
    let r = s.decide_at(&req(), T).unwrap();
    assert!(ok(r.overall_code));
    assert_eq!(
        backends(&r),
        r#"[{"backend_name":"a","model_name_override":"m"},{"backend_name":"a","model_name_override":""}]"#
    );
    // Spend a|m: every group is over.
    for _ in 0..2 {
        s.decide_at(
            &request(
                "ai",
                vec![desc(&[("backend_name", "a"), ("model_name_override", "m")])],
            ),
            T,
        )
        .unwrap();
    }
    let r = s.decide_at(&req(), T).unwrap();
    assert!(over(r.overall_code));
    assert_eq!(
        backends(&r),
        r#"[{"backend_name":"a","model_name_override":""}]"#
    );
    assert_eq!(chosen(&r), "-");
    // Without the tenant descriptor nothing is offered.
    let mut only = req();
    only.descriptors.remove(2);
    let r = s.decide_at(&only, T).unwrap();
    assert_eq!(backends(&r), "-");
}

#[test]
fn global_quota_mode_puts_every_descriptor_in_a_quota_group() {
    let yaml = "domain: d\ndescriptors:\n  - key: a\n    rate_limit: {unit: minute, requests_per_unit: 1}\n  - key: b\n    rate_limit: {unit: minute, requests_per_unit: 1}\n  - key: u\n    rate_limit: {unlimited: true}\n";
    let s = service(yaml)
        .with_global_quota_mode(true)
        .with_response_dynamic_metadata(true);
    let req = |keys: &[&str]| request("d", keys.iter().map(|k| desc(&[(*k, "1")])).collect());
    assert!(ok(s
        .decide_at(&req(&["a", "b", "u"]), T)
        .unwrap()
        .overall_code));
    let r = s.decide_at(&req(&["a", "b", "u"]), T).unwrap();
    assert!(
        over(r.overall_code),
        "both groups over; unlimited is in none"
    );
    assert!(
        !r.dynamic_metadata
            .unwrap()
            .fields
            .contains_key("passedBackends")
    );
    // An unmatched descriptor is a group too, and never spent, so the
    // service never refuses beside one: as the upstream QUOTA_MODE does.
    let r = s.decide_at(&req(&["a", "b", "zzz"]), T).unwrap();
    assert!(ok(r.overall_code));
    assert!(over(r.statuses[0].code) && over(r.statuses[1].code));
    // Without global quota mode the same counters refuse.
    let s = service(yaml);
    s.decide_at(&req(&["a"]), T).unwrap();
    assert!(over(
        s.decide_at(&req(&["a", "zzz"]), T).unwrap().overall_code
    ));
}

#[test]
fn a_quota_descriptor_over_its_limit_does_not_take_the_headers() {
    let yaml = "domain: d\ndescriptors:\n  - key: n\n    rate_limit: {unit: minute, requests_per_unit: 1}\n  - key: q\n    quota_mode: true\n    rate_limit: {unit: hour, requests_per_unit: 1}\n";
    let s = service(yaml).with_response_headers(ResponseHeaders::default());
    s.decide_at(&request("d", vec![desc(&[("q", "1")])]), T)
        .unwrap();
    // n reaches 0 left without going over; q is over. The headers stay on
    // n, the first with the least left, where an over descriptor outside
    // quota mode would have taken them.
    let r = s
        .decide_at(
            &request("d", vec![desc(&[("n", "1")]), desc(&[("q", "1")])]),
            T + 10,
        )
        .unwrap();
    assert!(over(r.overall_code), "q's is the only quota group, spent");
    assert!(ok(r.statuses[0].code) && over(r.statuses[1].code));
    let reset = r
        .response_headers_to_add
        .iter()
        .find(|h| h.key == "RateLimit-Reset")
        .unwrap();
    assert_eq!(reset.value, "50", "n's minute, not q's hour");
}

#[test]
fn dynamic_metadata_describes_the_request() {
    let s = service(QUOTA).with_response_dynamic_metadata(true);
    let mut req = services();
    req.hits_addend = 0;
    req.descriptors[0].hits_addend = Some(protobuf::UInt64Value { value: 0 });
    req.descriptors[1].limit = Some(RateLimitOverride {
        requests_per_unit: 42,
        unit: RateLimitUnit::Hour.into(),
        unit_multiplier: None,
    });
    let r = s.decide_at(&req, T).unwrap();
    let m = r.dynamic_metadata.unwrap();
    // The override's descriptor has no metadata: an override is a limit
    // of the request's own, outside quota mode.
    assert_eq!(
        struct_json(&m),
        r#"{"descriptors":[{"entries":["service=service_1"],"hitsAddend":0},{"entries":["service=service_2"],"limit":"requests_per_unit:42 unit:HOUR"}],"domain":"rl","metadata":{"service_with_quota":{"name":"service_1"}}}"#
    );
    req.hits_addend = 3;
    let m = s.decide_at(&req, T).unwrap().dynamic_metadata.unwrap();
    assert_eq!(json(&m.fields["hitsAddend"]), "3");
}

#[test]
fn metadata_values_keep_their_types() {
    let yaml = "domain: d\ndescriptors:\n  - key: k\n    rate_limit: {unit: minute, requests_per_unit: 9}\n    metadata:\n      s: text\n      n: 1.5\n      b: off\n      z: ~\n      l: [1, two]\n";
    let s = service(yaml).with_response_dynamic_metadata(true);
    let r = s
        .decide_at(&request("d", vec![desc(&[("k", "v")])]), T)
        .unwrap();
    assert_eq!(
        chosen(&r),
        r#"{"b":false,"l":[1,"two"],"n":1.5,"s":"text","z":null}"#
    );
    // A descriptor in shadow mode passes, so its metadata is returned
    // even over its limit.
    let yaml = "domain: d\ndescriptors:\n  - key: k\n    shadow_mode: true\n    rate_limit: {unit: minute, requests_per_unit: 0}\n    metadata: {m: 1}\n";
    let s = service(yaml).with_response_dynamic_metadata(true);
    let r = s
        .decide_at(&request("d", vec![desc(&[("k", "v")])]), T)
        .unwrap();
    assert_eq!(chosen(&r), r#"{"m":1}"#);
}

#[test]
fn overrides_print_as_go_prints_them() {
    let o = |rpu, unit, mult: Option<u32>| RateLimitOverride {
        requests_per_unit: rpu,
        unit,
        unit_multiplier: mult.map(|value| protobuf::UInt32Value { value }),
    };
    assert_eq!(
        override_text(&o(10, 2, None)),
        "requests_per_unit:10 unit:MINUTE"
    );
    assert_eq!(
        override_text(&o(10, 1, Some(30))),
        "requests_per_unit:10 unit:SECOND unit_multiplier:{value:30}"
    );
    assert_eq!(override_text(&o(0, 0, Some(0))), "unit_multiplier:{}");
    assert_eq!(override_text(&o(0, 99, None)), "unit:99");
    assert_eq!(override_text(&o(0, 0, None)), "");
}
