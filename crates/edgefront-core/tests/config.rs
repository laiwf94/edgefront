//! The config loader against steer: its Go test suite ported case for case,
//! every example file of steer's, in examples/steer (in JSON and in TOML), a
//! corpus of edge cases with steer's own verdicts, and properties over
//! generated configs.

use std::path::{Path, PathBuf};
use std::time::Duration;

use edgefront_core::config::{
    Cohort, Config, ConfigError, Format, HeaderAction, HeaderAdd, HeaderEdits, HostRewrite, Mirror,
    MirrorBatch, Policy, Retry, RetryOverride, TlsVersion, ValueMatch, ValueTest, WeightedCluster,
    defaults, limits,
};
use proptest::prelude::*;

const FULL: &str = r#"{
  "listen": ":8080",
  "admin_listen": "127.0.0.1:9901",
  "trusted_proxies": ["10.0.0.0/8", "192.168.1.7"],
  "routes": [
    {"host": "API.example.com", "path_prefix": "/v1/", "cluster": "api"},
    {"cluster": "web"}
  ],
  "clusters": [
    {
      "name": "api",
      "policy": "maglev",
      "hash_header": "x-user-id",
      "endpoints": [
        {"address": "10.0.1.1:9000", "weight": 3},
        {"address": "api-backup.internal:9000", "priority": 1}
      ],
      "connect_timeout": "250ms",
      "timeout": "0s",
      "max_requests": 50,
      "panic_threshold_percent": 0,
      "health_check": {"path": "/healthz", "interval": "2s", "jitter": "200ms", "timeout": "500ms",
                       "healthy_threshold": 1, "unhealthy_threshold": 3, "host": "health.internal"},
      "outlier_detection": {"consecutive_gateway_failures": 0, "interval": "1s", "base_ejection_time": "5s",
                            "max_ejection_percent": 50, "success_rate_minimum_hosts": 2,
                            "success_rate_request_volume": 20, "success_rate_stdev_factor": 1.5},
      "retry": {"max_retries": 3, "retry_on": [503], "per_try_timeout": "300ms", "backoff_base": "10ms",
                "backoff_max": "100ms", "max_body_bytes": 1024,
                "budget": {"ratio": 0.1, "min_per_second": 2, "window": "5s"}}
    },
    {"name": "web", "endpoints": [{"address": "[::1]:8081"}]}
  ]
}"#;

const MINIMAL: &str = r#"{"listen":":80","routes":[{"cluster":"a"}],"clusters":[{"name":"a","endpoints":[{"address":"h:1"}]}]}"#;

fn parse(s: &str) -> Result<Config, ConfigError> {
    Config::from_json(s.as_bytes())
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn steer_examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/steer")
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

#[test]
fn parses_the_full_example() {
    let c = parse(FULL).unwrap();
    assert_eq!(c.listen, ":8080");
    assert_eq!(c.trusted_proxies.len(), 2);
    assert_eq!(c.trusted_proxies[1].to_string(), "192.168.1.7/32");
    assert_eq!(c.routes[0].host, "api.example.com");
    assert_eq!(c.routes[1].host, "*");
    assert_eq!(c.routes[1].path_prefix, "/");
    let api = &c.clusters[0];
    assert_eq!(api.policy, Policy::Maglev);
    assert_eq!(api.hash_header.as_deref(), Some("X-User-Id"));
    assert_eq!(api.timeout, Duration::ZERO);
    assert_eq!(api.max_requests, 50);
    assert_eq!(api.panic_threshold_percent, 0);
    assert_eq!(api.connect_timeout, ms(250));
    assert_eq!(api.endpoints[0].weight, 3);
    assert_eq!(api.endpoints[1].priority, 1);
    assert_eq!(api.endpoints[1].weight, 1);
    let h = api.health_check.as_ref().unwrap();
    assert_eq!(h.interval, ms(2000));
    assert_eq!(h.healthy_threshold, 1);
    assert_eq!(h.host, "health.internal");
    let o = api.outlier_detection.as_ref().unwrap();
    assert_eq!(o.consecutive_gateway_failures, 0);
    assert_eq!(o.max_ejection_time, defaults::MAX_EJECTION_TIME);
    assert_eq!(o.success_rate_stdev_factor, 1.5);
    let r = api.retry.as_ref().unwrap();
    assert_eq!(r.max_retries, 3);
    assert_eq!(r.retry_on, [503]);
    assert_eq!(r.max_body_bytes, 1024);
    assert_eq!(r.budget.window, ms(5000));
    assert_eq!(r.budget.ratio, 0.1);
    let web = &c.clusters[1];
    assert_eq!(web.policy, Policy::RoundRobin);
    assert_eq!(web.hash_header, None);
    assert_eq!(web.timeout, defaults::TIMEOUT);
    assert_eq!(web.max_requests, defaults::MAX_REQUESTS);
    assert!(web.health_check.is_none() && web.outlier_detection.is_none() && web.retry.is_none());
    assert_eq!(web.panic_threshold_percent, 50);
}

#[test]
fn applies_defaults() {
    let c = parse(
        r#"{"listen":":80","routes":[{"cluster":"a"}],"clusters":[{"name":"a","endpoints":[{"address":"h:1"}],
            "health_check":{"path":"/"},"outlier_detection":{},"retry":{"budget":{}}}]}"#,
    )
    .unwrap();
    assert_eq!(c.admin_listen, defaults::ADMIN_LISTEN);
    let a = &c.clusters[0];
    let h = a.health_check.as_ref().unwrap();
    assert_eq!(h.interval, defaults::HEALTH_INTERVAL);
    assert_eq!(h.timeout, defaults::HEALTH_TIMEOUT);
    assert_eq!(h.unhealthy_threshold, 2);
    let o = a.outlier_detection.as_ref().unwrap();
    assert_eq!(o.consecutive_gateway_failures, 5);
    assert_eq!(o.max_ejection_percent, 10);
    assert_eq!(o.success_rate_minimum_hosts, 5);
    let r = a.retry.as_ref().unwrap();
    assert_eq!(r.max_retries, 2);
    assert_eq!(r.retry_on, defaults::RETRY_ON);
    assert_eq!(r.backoff_max, defaults::BACKOFF_MAX);
    assert_eq!(r.budget.min_per_second, 10);

    // A short interval lowers the default probe timeout to fit.
    let c = parse(
        r#"{"listen":":80","routes":[{"cluster":"a"}],"clusters":[{"name":"a","endpoints":[{"address":"h:1"}],
            "health_check":{"path":"/","interval":"100ms"}}]}"#,
    )
    .unwrap();
    assert_eq!(
        c.clusters[0].health_check.as_ref().unwrap().timeout,
        ms(100)
    );
    // A long base ejection time raises the default maximum, and a long
    // backoff base raises the default backoff maximum.
    let c = parse(
        r#"{"listen":":80","routes":[{"cluster":"a"}],"clusters":[{"name":"a","endpoints":[{"address":"h:1"}],
            "outlier_detection":{"base_ejection_time":"10m"},"retry":{"backoff_base":"1s"}}]}"#,
    )
    .unwrap();
    let a = &c.clusters[0];
    assert_eq!(
        a.outlier_detection.as_ref().unwrap().max_ejection_time,
        ms(600_000)
    );
    assert_eq!(a.retry.as_ref().unwrap().backoff_max, ms(1000));
}

/// steer's TestErrors: each input fails, with a message that mentions the
/// given text.
#[test]
fn rejects_with_the_field_path() {
    let base = |cluster: &str| {
        format!(r#"{{"listen":":80","routes":[{{"cluster":"a"}}],"clusters":[{cluster}]}}"#)
    };
    let ep = r#""endpoints":[{"address":"h:1"}]"#;
    let with = |extra: &str| base(&format!(r#"{{"name":"a",{ep},{extra}}}"#));
    let route =
        |r: &str| format!(r#"{{"listen":":80","routes":[{r}],"clusters":[{{"name":"a",{ep}}}]}}"#);
    let cases: Vec<(String, &str)> = vec![
        ("not json".into(), "invalid JSON"),
        (r#"{"listen":":80"} {}"#.into(), "trailing data"),
        (r#"{"listen":":80","x":1}"#.into(), "unknown field"),
        ("{}".into(), "listen: is required"),
        (r#"{"listen":"8080"}"#.into(), "not host:port"),
        (r#"{"listen":":99999"}"#.into(), "port"),
        (
            r#"{"listen":"example.com:80"}"#.into(),
            "must be an IP address",
        ),
        (
            r#"{"listen":":80","admin_listen":":80"}"#.into(),
            "must differ",
        ),
        (
            r#"{"listen":":80","admin_listen":"x"}"#.into(),
            "admin_listen",
        ),
        (
            r#"{"listen":":80","trusted_proxies":["10.0.0.1/8"]}"#.into(),
            "host bits set",
        ),
        (
            r#"{"listen":":80","trusted_proxies":["nope"]}"#.into(),
            "not an IP address",
        ),
        (
            r#"{"listen":":80","routes":[]}"#.into(),
            "at least one route",
        ),
        (
            r#"{"listen":":80","clusters":[]}"#.into(),
            "at least one cluster",
        ),
        (with(r#""timeout":5"#), "durations are strings"),
        (with(r#""timeout":"soon""#), "invalid duration"),
        (
            base(&format!(r#"{{"name":"a b",{ep}}}"#)),
            "name: must be 1 to 64",
        ),
        (
            base(&format!(r#"{{"name":"a",{ep}}},{{"name":"a",{ep}}}"#)),
            "duplicate cluster",
        ),
        (
            base(&format!(r#"{{"name":"a","policy":"random",{ep}}}"#)),
            "policy",
        ),
        (
            base(&format!(r#"{{"name":"a","policy":"maglev",{ep}}}"#)),
            "hash_header: is required",
        ),
        (
            base(&format!(
                r#"{{"name":"a","policy":"maglev","hash_header":"bad header",{ep}}}"#
            )),
            "hash_header",
        ),
        (
            base(&format!(r#"{{"name":"a","hash_header":"X-Id",{ep}}}"#)),
            "only used with the maglev",
        ),
        (
            base(r#"{"name":"a","endpoints":[]}"#),
            "at least one endpoint",
        ),
        (
            base(r#"{"name":"a","endpoints":[{"address":"h"}]}"#),
            "not host:port",
        ),
        (
            base(r#"{"name":"a","endpoints":[{"address":"h:0"}]}"#),
            "port",
        ),
        (
            base(r#"{"name":"a","endpoints":[{"address":"h:01"}]}"#),
            "port",
        ),
        (
            base(r#"{"name":"a","endpoints":[{"address":"-h:1"}]}"#),
            "not a valid DNS name",
        ),
        (
            base(r#"{"name":"a","endpoints":[{"address":"h_x:1"}]}"#),
            "not a valid DNS name",
        ),
        (
            base(r#"{"name":"a","endpoints":[{"address":":1"}]}"#),
            "1 to 253",
        ),
        (
            base(r#"{"name":"a","endpoints":[{"address":"h:1"},{"address":"h:1"}]}"#),
            "duplicate address",
        ),
        (
            base(r#"{"name":"a","endpoints":[{"address":"h:1","weight":0}]}"#),
            "weight: must be between 1 and 1000",
        ),
        (
            base(r#"{"name":"a","endpoints":[{"address":"h:1","priority":8}]}"#),
            "priority",
        ),
        (with(r#""max_requests":0"#), "max_requests"),
        (with(r#""connect_timeout":"0s""#), "connect_timeout"),
        (
            with(r#""panic_threshold_percent":101"#),
            "panic_threshold_percent",
        ),
        (with(r#""health_check":{"path":"healthz"}"#), "path"),
        (with(r#""health_check":{"path":"/a b"}"#), "path"),
        (with(r#""health_check":{"path":"/","host":"a b"}"#), "host"),
        (
            with(r#""health_check":{"path":"/","interval":"1s","timeout":"2s"}"#),
            "must not exceed interval",
        ),
        (
            with(r#""health_check":{"path":"/","interval":"1s","jitter":"2s"}"#),
            "must not exceed interval",
        ),
        (
            with(r#""health_check":{"path":"/","healthy_threshold":0}"#),
            "healthy_threshold",
        ),
        (
            with(r#""outlier_detection":{"base_ejection_time":"10s","max_ejection_time":"5s"}"#),
            "not be less than base",
        ),
        (
            with(r#""outlier_detection":{"success_rate_stdev_factor":0}"#),
            "stdev_factor",
        ),
        (
            with(r#""outlier_detection":{"max_ejection_percent":-1}"#),
            "max_ejection_percent",
        ),
        (with(r#""retry":{"max_retries":6}"#), "max_retries"),
        (with(r#""retry":{"retry_on":[404]}"#), "5xx"),
        (
            with(r#""retry":{"retry_on":[503,503]}"#),
            "duplicate status",
        ),
        (
            with(r#""timeout":"1s","retry":{"per_try_timeout":"2s"}"#),
            "must not exceed the cluster timeout",
        ),
        (
            with(r#""retry":{"backoff_base":"1s","backoff_max":"10ms"}"#),
            "backoff_max",
        ),
        (with(r#""retry":{"max_body_bytes":-1}"#), "max_body_bytes"),
        (with(r#""retry":{"budget":{"ratio":1.5}}"#), "ratio"),
        (
            with(r#""retry":{"budget":{"window":"1500ms"}}"#),
            "whole number of seconds",
        ),
        (
            with(r#""retry":{"budget":{"min_per_second":-1}}"#),
            "min_per_second",
        ),
        (
            format!(
                r#"{{"listen":":80","routes":[{{"cluster":"b"}}],"clusters":[{{"name":"a",{ep}}}]}}"#
            ),
            "unknown cluster",
        ),
        (
            route(r#"{"cluster":"a"},{"cluster":"a"}"#),
            "duplicate route",
        ),
        (route(r#"{"cluster":"a","host":"a.com:80"}"#), "no port"),
        (route(r#"{"cluster":"a","host":"*.*.com"}"#), "*.suffix"),
        (
            route(r#"{"cluster":"a","path_prefix":"api"}"#),
            "must start with",
        ),
        (
            route(r#"{"cluster":"a","path_prefix":"/a/../b"}"#),
            "segments",
        ),
        (route(r#"{"cluster":"a","path_prefix":"//a"}"#), "segments"),
        (
            route(r#"{"cluster":"a","path_prefix":"/a%2f"}"#),
            "must not contain",
        ),
        (
            route(&format!(
                r#"{{"cluster":"a","path_prefix":"/{}"}}"#,
                "a".repeat(1100)
            )),
            "at most 1024",
        ),
    ];
    for (input, want) in cases {
        match parse(&input) {
            Ok(_) => panic!("accepted {input}"),
            Err(e) => assert!(
                e.to_string().contains(want),
                "{input}\n  err = {e}\n  want it to mention {want:?}"
            ),
        }
    }
}

/// Routes with conditions beyond host and prefix, and weighted splits.
#[test]
fn parses_route_conditions_and_splits() {
    let doc = r#"{"listen":":80","clusters":[
        {"name":"stable","endpoints":[{"address":"h:1"}]},
        {"name":"canary","endpoints":[{"address":"h:2"}]}],
      "routes":[
        {"host":"API.example.com","path":"/v1/items","methods":["GET","HEAD","GET"],
         "headers":[{"name":"X-Canary","exact":"On","ignore_case":true},
                    {"name":"x-debug","present":true,"invert":true},
                    {"name":"x-tier","regex":"gold|silver","missing_as_empty":true}],
         "query":[{"name":"v","range":{"start":2,"end":5}},{"name":"Beta","absent":true},
                  {"name":"q","prefix":"a"},{"name":"r","suffix":"z"},{"name":"s","contains":"m"}],
         "cluster":"stable"},
        {"path_regex":"/v[0-9]+/.*","ignore_case":true,
         "weighted_clusters":{"clusters":[{"name":"stable","weight":99},{"name":"canary","weight":1}],
                              "cohort":{"cookie":"uid"},"salt":"rollout-7"}},
        {"path_prefix":"/h","weighted_clusters":{"clusters":[{"name":"canary","weight":0},{"name":"stable","weight":1}],"cohort":{"header":"X-User"}}},
        {"path_prefix":"/c","weighted_clusters":{"clusters":[{"name":"canary","weight":5}],"cohort":{"client_address":true}}},
        {"cluster":"stable"}]}"#;
    let c = parse(doc).unwrap();
    let r = &c.routes[0];
    assert_eq!(
        (r.host.as_str(), r.path.as_str(), r.path_prefix.as_str()),
        ("api.example.com", "/v1/items", "")
    );
    assert_eq!(r.methods, ["GET", "HEAD"]);
    assert!(r.has_conditions());
    assert_eq!(
        r.headers[0],
        ValueMatch {
            name: "x-canary".into(),
            test: ValueTest::Exact("On".into()),
            ignore_case: true,
            invert: false,
            missing_as_empty: false,
        }
    );
    assert_eq!(r.headers[1].test, ValueTest::Present);
    assert!(r.headers[1].invert);
    assert!(r.headers[2].missing_as_empty);
    assert_eq!(r.query[0].test, ValueTest::Range { start: 2, end: 5 });
    assert_eq!(
        (r.query[1].name.as_str(), &r.query[1].test),
        ("Beta", &ValueTest::Absent)
    );
    assert_eq!(r.targets(), [("stable", 1)]);

    let r = &c.routes[1];
    assert!(r.ignore_case && r.path_prefix.is_empty() && r.cluster.is_empty());
    let w = r.weighted_clusters.as_ref().unwrap();
    assert_eq!(
        w.clusters,
        [
            WeightedCluster {
                name: "stable".into(),
                weight: 99
            },
            WeightedCluster {
                name: "canary".into(),
                weight: 1
            }
        ]
    );
    assert_eq!(w.cohort, Some(Cohort::Cookie("uid".into())));
    assert_eq!(w.salt, "rollout-7");
    assert_eq!(r.targets(), [("stable", 99), ("canary", 1)]);
    let cohort = |i: usize| {
        c.routes[i]
            .weighted_clusters
            .as_ref()
            .unwrap()
            .cohort
            .clone()
    };
    assert_eq!(cohort(2), Some(Cohort::Header("x-user".into())));
    assert_eq!(cohort(3), Some(Cohort::ClientAddress));
    assert!(!c.routes[4].has_conditions());
    assert_eq!(c.routes[4].path_prefix, "/");

    // Back to JSON and in again; a steer route prints only steer's fields.
    let json = serde_json::to_value(&c).unwrap();
    assert_eq!(
        json["routes"][4],
        serde_json::json!({"host":"*","path_prefix":"/","cluster":"stable"})
    );
    assert_eq!(
        json["routes"][0]["headers"][1],
        serde_json::json!({"name":"x-debug","present":true,"invert":true})
    );
    assert_eq!(
        json["routes"][3]["weighted_clusters"]["cohort"],
        serde_json::json!({"client_address":true})
    );
    assert_eq!(parse(&json.to_string()).unwrap(), c);

    // The same in TOML.
    let toml = r#"listen = ":80"
[[clusters]]
name = "a"
endpoints = [{address = "h:1"}]
[[routes]]
path = "/x"
methods = ["PUT"]
headers = [{name = "x-a", suffix = "z"}]
[routes.weighted_clusters]
clusters = [{name = "a", weight = 3}]
cohort = {header = "x-user"}
"#;
    let c = Config::parse(toml.as_bytes(), Format::Toml).unwrap();
    assert_eq!(c.routes[0].headers[0].test, ValueTest::Suffix("z".into()));
    assert_eq!(c.routes[0].targets(), [("a", 3)]);
}

/// A route's mirror, with its defaults, in JSON and in TOML.
#[test]
fn parses_route_mirror() {
    let doc = r#"{"listen":":80","clusters":[
        {"name":"live","endpoints":[{"address":"h:1"}]},
        {"name":"shadow","endpoints":[{"address":"h:2"}]}],
      "routes":[
        {"path_prefix":"/a","cluster":"live","mirror":{"cluster":"shadow"}},
        {"path_prefix":"/b","cluster":"live",
         "mirror":{"cluster":"shadow","sample_per_million":2500,"max_body_bytes":0,
                   "timeout":"250ms","max_in_flight":8,"max_connections":2,
                   "shadow_host_suffix":false}},
        {"path_prefix":"/c","cluster":"live","mirror":{"cluster":"live","sample_per_million":0}},
        {"cluster":"live"}]}"#;
    let c = parse(doc).unwrap();
    assert_eq!(
        c.routes[0].mirror,
        Some(Mirror {
            cluster: "shadow".into(),
            sample_per_million: defaults::MIRROR_SAMPLE_PER_MILLION,
            max_body_bytes: defaults::MIRROR_BODY_BYTES,
            timeout: defaults::MIRROR_TIMEOUT,
            max_in_flight: defaults::MIRROR_MAX_IN_FLIGHT,
            max_connections: defaults::MIRROR_MAX_CONNECTIONS,
            shadow_host_suffix: true,
            batch: None,
        })
    );
    assert_eq!(
        c.routes[1].mirror,
        Some(Mirror {
            cluster: "shadow".into(),
            sample_per_million: 2500,
            max_body_bytes: 0,
            timeout: ms(250),
            max_in_flight: 8,
            max_connections: 2,
            shadow_host_suffix: false,
            batch: None,
        })
    );
    // A route may mirror to its own cluster, and a zero sample is a
    // mirror switched off without deleting it.
    let m = c.routes[2].mirror.as_ref().unwrap();
    assert_eq!((m.cluster.as_str(), m.sample_per_million), ("live", 0));
    assert_eq!(c.routes[3].mirror, None);
    // A mirror is no condition: two routes that differ only in it are
    // still duplicates.
    assert!(!c.routes[0].has_conditions());

    let json = serde_json::to_value(&c).unwrap();
    assert_eq!(
        json["routes"][1]["mirror"],
        serde_json::json!({"cluster":"shadow","sample_per_million":2500,"max_body_bytes":0,
                           "timeout":"250ms","max_in_flight":8,"max_connections":2,
                           "shadow_host_suffix":false})
    );
    assert!(json["routes"][3].get("mirror").is_none());
    assert_eq!(parse(&json.to_string()).unwrap(), c);

    let toml = r#"listen = ":80"
[[clusters]]
name = "a"
endpoints = [{address = "h:1"}]
[[routes]]
cluster = "a"
[routes.mirror]
cluster = "a"
sample_per_million = 10000
timeout = "2s"
"#;
    let c = Config::parse(toml.as_bytes(), Format::Toml).unwrap();
    let m = c.routes[0].mirror.as_ref().unwrap();
    assert_eq!((m.sample_per_million, m.timeout), (10_000, ms(2000)));

    let dup = r#"{"listen":":80","clusters":[{"name":"a","endpoints":[{"address":"h:1"}]}],
      "routes":[{"cluster":"a"},{"cluster":"a","mirror":{"cluster":"a"}}]}"#;
    assert!(
        parse(dup)
            .unwrap_err()
            .to_string()
            .contains("duplicate route")
    );
}

/// A mirror's `batch`, with its defaults, printed back unchanged, and its
/// limits refused with their field paths.
#[test]
fn parses_mirror_batch() {
    let doc = r#"{"listen":":80","clusters":[
        {"name":"live","endpoints":[{"address":"h:1"}]},
        {"name":"shadow","endpoints":[{"address":"h:2"}]}],
      "routes":[
        {"path_prefix":"/a","cluster":"live","mirror":{"cluster":"shadow","batch":{}}},
        {"path_prefix":"/b","cluster":"live",
         "mirror":{"cluster":"shadow","batch":{"max_batch":32,"window":"5ms"}}},
        {"path_prefix":"/c","cluster":"live",
         "mirror":{"cluster":"shadow","timeout":"1ms","batch":{"max_batch":1}}}]}"#;
    let c = parse(doc).unwrap();
    let batch = |i: usize| c.routes[i].mirror.as_ref().unwrap().batch.clone();
    assert_eq!(
        batch(0),
        Some(MirrorBatch {
            max_batch: defaults::MIRROR_MAX_BATCH,
            window: defaults::MIRROR_BATCH_WINDOW,
        })
    );
    assert_eq!(
        batch(1),
        Some(MirrorBatch {
            max_batch: 32,
            window: ms(5),
        })
    );
    // A batch of one gathers nothing, so its window is not held against
    // the timeout.
    assert_eq!(batch(2).map(|b| b.max_batch), Some(1));
    let json = serde_json::to_value(&c).unwrap();
    assert_eq!(
        json["routes"][1]["mirror"]["batch"],
        serde_json::json!({"max_batch":32,"window":"5ms"})
    );
    assert_eq!(parse(&json.to_string()).unwrap(), c);

    let refused = |batch: &str, timeout: &str| {
        let doc = format!(
            r#"{{"listen":":80","clusters":[{{"name":"a","endpoints":[{{"address":"h:1"}}]}}],
              "routes":[{{"cluster":"a","mirror":{{"cluster":"a","timeout":"{timeout}","batch":{batch}}}}}]}}"#
        );
        parse(&doc).unwrap_err().to_string()
    };
    let e = refused(r#"{"max_batch":0}"#, "1s");
    assert!(e.contains("routes[0].mirror.batch.max_batch"), "{e}");
    let e = refused(r#"{"max_batch":257}"#, "1s");
    assert!(e.contains("routes[0].mirror.batch.max_batch"), "{e}");
    let e = refused(r#"{"window":"500us"}"#, "1s");
    assert!(e.contains("routes[0].mirror.batch.window"), "{e}");
    let e = refused(r#"{"window":"101ms"}"#, "1s");
    assert!(e.contains("routes[0].mirror.batch.window"), "{e}");
    let e = refused(r#"{"window":"50ms"}"#, "50ms");
    assert!(
        e.contains("routes[0].mirror.batch.window")
            && e.contains("shorter than the mirror's timeout"),
        "{e}"
    );
    let e = refused(r#"{"size":4}"#, "1s");
    assert!(e.contains("size"), "{e}");
}

/// A route's timeout, retry override, header edits and host rewrite, in
/// JSON and in TOML, printed back unchanged.
#[test]
fn parses_route_policy() {
    let doc = r#"{"listen":":80","clusters":[
        {"name":"a","endpoints":[{"address":"h:1"}],"timeout":"10s",
         "retry":{"max_retries":2,"per_try_timeout":"2s","backoff_base":"50ms","backoff_max":"100ms"}},
        {"name":"b","endpoints":[{"address":"h:2"}]}],
      "routes":[
        {"path_prefix":"/a","cluster":"a","timeout":"3s",
         "retry":{"max_retries":0}},
        {"path_prefix":"/b","cluster":"b","timeout":"0s",
         "retry":{"retry_on":[502,503],"per_try_timeout":"500ms","backoff_base":"200ms","max_body_bytes":0},
         "request_headers":{"remove":["X-Secret"],
           "add":[{"name":"X-Route","value":"b"},{"name":"x-env","value":"prod","action":"overwrite"},
                  {"name":"x-a","value":"","action":"add_if_absent"},
                  {"name":"x-b","value":"1","action":"overwrite_if_present"},
                  {"name":"x-c","value":"2","action":"append"}]},
         "response_headers":{"remove":["x-internal"]},
         "host_rewrite":{"literal":"backend.internal:8080"}},
        {"path_prefix":"/c","cluster":"a","host_rewrite":{"header":"X-Upstream-Host"}},
        {"path_prefix":"/d","cluster":"a","host_rewrite":{"endpoint":true},
         "retry":{"backoff_base":"300ms"}},
        {"cluster":"a"}]}"#;
    let c = parse(doc).unwrap();
    let [a, b, cr, d, plain] = &c.routes[..] else {
        panic!("five routes")
    };
    assert_eq!(a.timeout, Some(ms(3000)));
    assert_eq!(
        a.retry,
        Some(RetryOverride {
            max_retries: Some(0),
            ..RetryOverride::default()
        })
    );
    assert!(a.has_policy() && !a.has_conditions());
    // Retries turned off on a cluster with a 2 s per-try timeout: the
    // route's own 3 s timeout fits either way.
    assert_eq!(
        a.retry.as_ref().unwrap().over(c.clusters[0].retry.as_ref()),
        None
    );

    assert_eq!(b.timeout, Some(Duration::ZERO));
    let o = b.retry.as_ref().unwrap();
    assert_eq!(o.retry_on, Some(vec![502, 503]));
    assert_eq!(o.max_body_bytes, Some(0));
    // On a cluster without retries the route's fields lie over the
    // defaults, and a base above the default cap raises the cap.
    let merged = o.over(None).unwrap();
    assert_eq!(
        merged,
        Retry {
            retry_on: vec![502, 503],
            per_try_timeout: ms(500),
            backoff_base: ms(200),
            backoff_max: ms(250),
            max_body_bytes: 0,
            ..Retry::defaults()
        }
    );
    assert_eq!(Retry::defaults().max_retries, defaults::MAX_RETRIES);
    assert_eq!(
        b.request_headers,
        HeaderEdits {
            remove: vec!["x-secret".into()],
            add: vec![
                HeaderAdd {
                    name: "x-route".into(),
                    value: "b".into(),
                    action: HeaderAction::Append,
                },
                HeaderAdd {
                    name: "x-env".into(),
                    value: "prod".into(),
                    action: HeaderAction::Overwrite,
                },
                HeaderAdd {
                    name: "x-a".into(),
                    value: String::new(),
                    action: HeaderAction::AddIfAbsent,
                },
                HeaderAdd {
                    name: "x-b".into(),
                    value: "1".into(),
                    action: HeaderAction::OverwriteIfPresent,
                },
                HeaderAdd {
                    name: "x-c".into(),
                    value: "2".into(),
                    action: HeaderAction::Append,
                },
            ],
        }
    );
    assert_eq!(b.response_headers.remove, ["x-internal"]);
    assert_eq!(
        b.host_rewrite,
        Some(HostRewrite::Literal("backend.internal:8080".into()))
    );
    assert_eq!(
        cr.host_rewrite,
        Some(HostRewrite::Header("x-upstream-host".into()))
    );
    assert_eq!(d.host_rewrite, Some(HostRewrite::Endpoint));
    // A base above the cluster's cap raises it, as in a cluster's block.
    let dr = d
        .retry
        .as_ref()
        .unwrap()
        .over(c.clusters[0].retry.as_ref())
        .unwrap();
    assert_eq!(
        (dr.backoff_base, dr.backoff_max, dr.max_retries),
        (ms(300), ms(300), 2)
    );
    assert!(!plain.has_policy());

    let json = serde_json::to_value(&c).unwrap();
    assert_eq!(
        json["routes"][1]["retry"],
        serde_json::json!({"retry_on":[502,503],"per_try_timeout":"500ms",
                           "backoff_base":"200ms","max_body_bytes":0})
    );
    assert_eq!(json["routes"][1]["timeout"], "0s");
    assert_eq!(
        json["routes"][1]["request_headers"]["add"][2],
        serde_json::json!({"name":"x-a","value":"","action":"add_if_absent"})
    );
    assert_eq!(
        json["routes"][1]["response_headers"],
        serde_json::json!({"remove":["x-internal"]})
    );
    assert_eq!(
        json["routes"][2]["host_rewrite"],
        serde_json::json!({"header":"x-upstream-host"})
    );
    assert_eq!(
        json["routes"][3]["host_rewrite"],
        serde_json::json!({"endpoint":true})
    );
    for key in [
        "timeout",
        "retry",
        "request_headers",
        "response_headers",
        "host_rewrite",
    ] {
        assert!(json["routes"][4].get(key).is_none(), "{key}");
    }
    assert_eq!(parse(&json.to_string()).unwrap(), c);

    let toml = r#"listen = ":80"
[[clusters]]
name = "a"
endpoints = [{address = "h:1"}]
[[routes]]
cluster = "a"
timeout = "250ms"
retry = {max_retries = 1, retry_on = [503]}
host_rewrite = {literal = "api.internal"}
[routes.request_headers]
add = [{name = "x-route", value = "t", action = "overwrite"}]
"#;
    let c = Config::parse(toml.as_bytes(), Format::Toml).unwrap();
    let r = &c.routes[0];
    assert_eq!(r.timeout, Some(ms(250)));
    assert_eq!(r.retry.as_ref().unwrap().max_retries, Some(1));
    assert_eq!(r.request_headers.add[0].action, HeaderAction::Overwrite);
    assert_eq!(
        r.host_rewrite,
        Some(HostRewrite::Literal("api.internal".into()))
    );
}

#[test]
fn rejects_bad_route_policy() {
    let route = |r: &str| {
        format!(
            r#"{{"listen":":80","clusters":[
                {{"name":"a","endpoints":[{{"address":"h:1"}}],"timeout":"1s"}},
                {{"name":"r","endpoints":[{{"address":"h:2"}}],"timeout":"10s",
                  "retry":{{"per_try_timeout":"2s","backoff_base":"100ms"}}}}],
              "routes":[{r}]}}"#
        )
    };
    let cases = [
        (
            r#"{"cluster":"a","timeout":"2h"}"#,
            "routes[0].timeout: must be between 0s and 1h0m0s",
        ),
        (
            r#"{"cluster":"a","timeout":"-1s"}"#,
            "routes[0].timeout: must be between",
        ),
        (r#"{"cluster":"a","timeout":5}"#, "routes[0].timeout"),
        (
            r#"{"cluster":"a","retry":{"max_retries":6}}"#,
            "routes[0].retry.max_retries: must be between 0 and 5",
        ),
        (
            r#"{"cluster":"a","retry":{"retry_on":[404]}}"#,
            "routes[0].retry.retry_on[0]: must be a 5xx status",
        ),
        (
            r#"{"cluster":"a","retry":{"retry_on":[503,503]}}"#,
            "routes[0].retry.retry_on[1]: duplicate status 503",
        ),
        (
            r#"{"cluster":"a","retry":{"per_try_timeout":"2h"}}"#,
            "routes[0].retry.per_try_timeout: must be between 0s and 1h0m0s",
        ),
        (
            r#"{"cluster":"a","retry":{"backoff_base":"0s"}}"#,
            "routes[0].retry.backoff_base: must be between 1ms and 1m0s",
        ),
        (
            r#"{"cluster":"a","retry":{"backoff_max":"2m"}}"#,
            "routes[0].retry.backoff_max: must be between 1ms and 1m0s",
        ),
        (
            r#"{"cluster":"a","retry":{"max_body_bytes":-1}}"#,
            "routes[0].retry.max_body_bytes: must be between 0 and 16777216",
        ),
        (
            r#"{"cluster":"a","retry":{"budget":{"ratio":1}}}"#,
            "unknown field \"budget\"",
        ),
        // Laid over the cluster: a cap below the cluster's base, a per-try
        // timeout above the route's or the cluster's timeout.
        (
            r#"{"cluster":"r","retry":{"backoff_max":"50ms"}}"#,
            "routes[0].retry.backoff_max: must not be less than backoff_base (100ms on cluster \"r\")",
        ),
        (
            r#"{"cluster":"a","retry":{"backoff_base":"20ms","backoff_max":"10ms"}}"#,
            "routes[0].retry.backoff_max: must not be less than backoff_base (20ms on cluster \"a\")",
        ),
        (
            r#"{"cluster":"a","retry":{"per_try_timeout":"2s"}}"#,
            "routes[0].retry.per_try_timeout: must not exceed the timeout (1s on cluster \"a\")",
        ),
        (
            r#"{"cluster":"r","timeout":"1s"}"#,
            "routes[0].timeout: must not be less than cluster \"r\"'s retry.per_try_timeout (2s)",
        ),
        (
            r#"{"weighted_clusters":{"clusters":[{"name":"a","weight":1},{"name":"r","weight":1}]},"timeout":"1500ms"}"#,
            "routes[0].timeout: must not be less than cluster \"r\"'s retry.per_try_timeout (2s)",
        ),
        (
            r#"{"cluster":"a","request_headers":{"remove":["Host"]}}"#,
            "routes[0].request_headers.remove[0]: host cannot be edited by a route",
        ),
        (
            r#"{"cluster":"a","request_headers":{"remove":[""]}}"#,
            "routes[0].request_headers.remove[0]: is required",
        ),
        (
            r#"{"cluster":"a","request_headers":{"add":[{"name":"transfer-encoding","value":"x"}]}}"#,
            "routes[0].request_headers.add[0].name: transfer-encoding cannot be edited by a route",
        ),
        (
            r#"{"cluster":"a","response_headers":{"add":[{"name":"bad name","value":"x"}]}}"#,
            "routes[0].response_headers.add[0].name: \"bad name\" is not a header name",
        ),
        (
            r#"{"cluster":"a","response_headers":{"add":[{"name":"x-a","value":"a\nb"}]}}"#,
            "routes[0].response_headers.add[0].value: is not a valid header value",
        ),
        (
            r#"{"cluster":"a","response_headers":{"add":[{"name":"x-a","value":"1","action":"prepend"}]}}"#,
            "routes[0].response_headers.add[0].action: unknown action \"prepend\"",
        ),
        (
            r#"{"cluster":"a","response_headers":{"add":[{"name":"x-a"}],"other":1}}"#,
            "unknown field",
        ),
        (
            r#"{"cluster":"a","host_rewrite":{}}"#,
            "routes[0].host_rewrite: set exactly one of literal, header and endpoint",
        ),
        (
            r#"{"cluster":"a","host_rewrite":{"literal":"a","endpoint":true}}"#,
            "routes[0].host_rewrite: set exactly one",
        ),
        (
            r#"{"cluster":"a","host_rewrite":{"literal":"user@a"}}"#,
            "routes[0].host_rewrite.literal: \"user@a\" is not a host or host:port",
        ),
        (
            r#"{"cluster":"a","host_rewrite":{"literal":"a/b"}}"#,
            "routes[0].host_rewrite.literal",
        ),
        (
            r#"{"cluster":"a","host_rewrite":{"header":"host"}}"#,
            "routes[0].host_rewrite.header: host cannot name the new host",
        ),
        (
            r#"{"cluster":"a","host_rewrite":{"header":"a b"}}"#,
            "routes[0].host_rewrite.header: \"a b\" is not a header name",
        ),
        (
            r#"{"cluster":"a","host_rewrite":"endpoint"}"#,
            "routes[0].host_rewrite: expected an object",
        ),
    ];
    for (r, want) in cases {
        match parse(&route(r)) {
            Ok(_) => panic!("{r}: accepted, want {want}"),
            Err(e) => assert!(e.to_string().contains(want), "{r}: {e}"),
        }
    }
    let long = "v".repeat(limits::MAX_HEADER_VALUE_LEN + 1);
    let err = parse(&route(&format!(
        r#"{{"cluster":"a","request_headers":{{"add":[{{"name":"x","value":"{long}"}}]}}}}"#
    )))
    .unwrap_err();
    assert!(
        err.to_string()
            .contains("routes[0].request_headers.add[0].value: longer than 8192 bytes")
    );
    let many: Vec<String> = (0..=limits::MAX_HEADER_EDITS)
        .map(|i| format!("\"x-{i}\""))
        .collect();
    let err = parse(&route(&format!(
        r#"{{"cluster":"a","response_headers":{{"remove":[{}]}}}}"#,
        many.join(",")
    )))
    .unwrap_err();
    assert!(
        err.to_string()
            .contains("routes[0].response_headers: at most 64 edits")
    );
    // Two routes that differ only in policy are still duplicates.
    let dup = route(r#"{"cluster":"a"},{"cluster":"a","timeout":"1s"}"#);
    assert!(
        parse(&dup)
            .unwrap_err()
            .to_string()
            .contains("duplicate route")
    );
    // What fits: a route timeout of zero lifts the limit above any per-try
    // timeout, and retries off need none.
    for ok in [
        r#"{"cluster":"r","timeout":"0s"}"#,
        r#"{"cluster":"r","timeout":"1s","retry":{"max_retries":0}}"#,
        r#"{"cluster":"r","timeout":"1s","retry":{"per_try_timeout":"1s"}}"#,
        r#"{"cluster":"a","retry":{"backoff_base":"2s"}}"#,
    ] {
        parse(&route(ok)).unwrap_or_else(|e| panic!("{ok}: {e}"));
    }
}

#[test]
fn rejects_bad_route_conditions() {
    let route = |r: &str| {
        format!(
            r#"{{"listen":":80","routes":[{r}],"clusters":[{{"name":"a","endpoints":[{{"address":"h:1"}}]}},{{"name":"b","endpoints":[{{"address":"h:2"}}]}}]}}"#
        )
    };
    let long = "a".repeat(1100);
    let cases: Vec<(String, &str)> = vec![
        (
            route(r#"{"cluster":"a","path":"/a","path_prefix":"/b"}"#),
            "routes[0]: set at most one of path_prefix, path and path_regex",
        ),
        (
            route(r#"{"cluster":"a","path":"a"}"#),
            "routes[0].path: must start with",
        ),
        (
            route(r#"{"cluster":"a","path":"/a/../b"}"#),
            "routes[0].path: must not contain empty",
        ),
        (
            route(r#"{"cluster":"a","path_regex":"/a("}"#),
            "routes[0].path_regex: is not a valid regex",
        ),
        (
            route(r#"{"cluster":"a","path_regex":"(?:a{100}){100}"}"#),
            "routes[0].path_regex: compiles to more than 262144 bytes",
        ),
        (
            route(&format!(r#"{{"cluster":"a","path_regex":"{long}"}}"#)),
            "routes[0].path_regex: must be at most 1024",
        ),
        (
            route(r#"{"cluster":"a","methods":["GET","BAD METHOD"]}"#),
            "routes[0].methods[1]: \"BAD METHOD\" is not a method name",
        ),
        (
            route(&format!(
                r#"{{"cluster":"a","methods":[{}]}}"#,
                vec!["\"GET\""; 33].join(",")
            )),
            "routes[0].methods: at most 32 methods",
        ),
        (
            route(r#"{"cluster":"a","headers":[{"exact":"1"}]}"#),
            "routes[0].headers[0].name: is required",
        ),
        (
            route(r#"{"cluster":"a","headers":[{"name":"bad name","exact":"1"}]}"#),
            "routes[0].headers[0].name: \"bad name\" is not a header name",
        ),
        (
            route(&format!(
                r#"{{"cluster":"a","query":[{{"name":"{long}","present":true}}]}}"#
            )),
            "routes[0].query[0].name: must be at most 1024",
        ),
        (
            route(r#"{"cluster":"a","headers":[{"name":"x"}]}"#),
            "routes[0].headers[0]: needs one of exact",
        ),
        (
            route(r#"{"cluster":"a","headers":[{"name":"x","present":false}]}"#),
            "routes[0].headers[0]: needs one of exact",
        ),
        (
            route(r#"{"cluster":"a","query":[{"name":"x","exact":"1","present":true}]}"#),
            "routes[0].query[0]: set only one of",
        ),
        (
            route(r#"{"cluster":"a","query":[{"name":"x","regex":"("}]}"#),
            "routes[0].query[0].regex: is not a valid regex",
        ),
        (
            route(&format!(
                r#"{{"cluster":"a","query":[{{"name":"x","contains":"{long}"}}]}}"#
            )),
            "routes[0].query[0].contains: must be at most 1024",
        ),
        (
            route(r#"{"cluster":"a","query":[{"name":"x","range":{"start":5,"end":5}}]}"#),
            "routes[0].query[0].range: start must be below end",
        ),
        (
            route(r#"{"cluster":"a","query":[{"name":"x","range":{"start":5}}]}"#),
            "routes[0].query[0].range: needs start and end",
        ),
        (
            route(&format!(
                r#"{{"cluster":"a","headers":[{}]}}"#,
                vec![r#"{"name":"x","present":true}"#; 33].join(",")
            )),
            "routes[0].headers: at most 32 conditions",
        ),
        (
            route(r#"{"cluster":"a","weighted_clusters":{"clusters":[{"name":"a","weight":1}]}}"#),
            "routes[0]: set cluster or weighted_clusters, not both",
        ),
        (
            route(r#"{"weighted_clusters":{}}"#),
            "routes[0].weighted_clusters.clusters: at least one cluster is required",
        ),
        (
            route(r#"{"weighted_clusters":{"clusters":[{"name":"z","weight":1}]}}"#),
            "routes[0].weighted_clusters.clusters[0].name: unknown cluster \"z\"",
        ),
        (
            route(
                r#"{"weighted_clusters":{"clusters":[{"name":"a","weight":1},{"name":"a","weight":1}]}}"#,
            ),
            "routes[0].weighted_clusters.clusters[1].name: duplicate cluster \"a\"",
        ),
        (
            route(r#"{"weighted_clusters":{"clusters":[{"name":"a"}]}}"#),
            "routes[0].weighted_clusters.clusters[0].weight: is required",
        ),
        (
            route(r#"{"weighted_clusters":{"clusters":[{"name":"a","weight":1000001}]}}"#),
            "routes[0].weighted_clusters.clusters[0].weight: must be between 0 and 1000000",
        ),
        (
            route(r#"{"weighted_clusters":{"clusters":[{"name":"a","weight":-1}]}}"#),
            "must be between 0 and 1000000",
        ),
        (
            route(
                r#"{"weighted_clusters":{"clusters":[{"name":"a","weight":0},{"name":"b","weight":0}]}}"#,
            ),
            "routes[0].weighted_clusters.clusters: the weights add up to zero",
        ),
        (
            route(&format!(
                r#"{{"weighted_clusters":{{"clusters":[{{"name":"a","weight":1}}],"salt":"{}"}}}}"#,
                "s".repeat(257)
            )),
            "routes[0].weighted_clusters.salt: must be at most 256",
        ),
        (
            route(r#"{"weighted_clusters":{"clusters":[{"name":"a","weight":1}],"cohort":{}}}"#),
            "routes[0].weighted_clusters.cohort: set exactly one of header, cookie and client_address",
        ),
        (
            route(
                r#"{"weighted_clusters":{"clusters":[{"name":"a","weight":1}],"cohort":{"header":"x","client_address":true}}}"#,
            ),
            "set exactly one of",
        ),
        (
            route(
                r#"{"weighted_clusters":{"clusters":[{"name":"a","weight":1}],"cohort":{"header":"a b"}}}"#,
            ),
            "routes[0].weighted_clusters.cohort.header: \"a b\" is not a header name",
        ),
        (
            route(
                r#"{"weighted_clusters":{"clusters":[{"name":"a","weight":1}],"cohort":{"cookie":"a=b"}}}"#,
            ),
            "routes[0].weighted_clusters.cohort.cookie: \"a=b\" is not a cookie name",
        ),
        (
            route(
                r#"{"cluster":"a","headers":[{"name":"x","exact":"1"}]},{"cluster":"b","headers":[{"name":"X","exact":"1"}]}"#,
            ),
            "routes[1]: routes[0] has the same host and conditions, so this route never matches",
        ),
        (
            route(
                r#"{"cluster":"a","methods":["GET","PUT"]},{"cluster":"b","methods":["PUT","GET"]}"#,
            ),
            "routes[1]: routes[0] has the same host",
        ),
        (
            route(r#"{"cluster":"a","methods":["GET"]},{"cluster":"b","methods":["GET"]}"#),
            "never matches",
        ),
        (
            route(r#"{"cluster":"a","headers":1}"#),
            "routes[0].headers: expected an array",
        ),
        (
            route(r#"{"cluster":"a","headers":[{"name":"x","exact":"1","other":1}]}"#),
            "unknown field",
        ),
        (
            route(r#"{"cluster":"a","mirror":{}}"#),
            "routes[0].mirror.cluster: is required",
        ),
        (
            route(r#"{"cluster":"a","mirror":{"cluster":"z"}}"#),
            "routes[0].mirror.cluster: unknown cluster \"z\"",
        ),
        (
            route(r#"{"cluster":"a","mirror":{"cluster":"b","sample_per_million":1000001}}"#),
            "routes[0].mirror.sample_per_million: must be between 0 and 1000000",
        ),
        (
            route(r#"{"cluster":"a","mirror":{"cluster":"b","sample_per_million":-1}}"#),
            "routes[0].mirror.sample_per_million: must be between 0 and 1000000",
        ),
        (
            route(r#"{"cluster":"a","mirror":{"cluster":"b","max_body_bytes":16777217}}"#),
            "routes[0].mirror.max_body_bytes: must be between 0 and 16777216",
        ),
        (
            route(r#"{"cluster":"a","mirror":{"cluster":"b","timeout":"0s"}}"#),
            "routes[0].mirror.timeout: must be between 1ms and 1m0s",
        ),
        (
            route(r#"{"cluster":"a","mirror":{"cluster":"b","timeout":"2m"}}"#),
            "routes[0].mirror.timeout: must be between 1ms and 1m0s",
        ),
        (
            route(r#"{"cluster":"a","mirror":{"cluster":"b","timeout":5}}"#),
            "routes[0].mirror.timeout",
        ),
        (
            route(r#"{"cluster":"a","mirror":{"cluster":"b","max_in_flight":0}}"#),
            "routes[0].mirror.max_in_flight: must be between 1 and 65536",
        ),
        (
            route(r#"{"cluster":"a","mirror":{"cluster":"b","max_connections":0}}"#),
            "routes[0].mirror.max_connections: must be between 1 and 4096",
        ),
        (
            route(r#"{"cluster":"a","mirror":{"cluster":"b","max_connections":4097}}"#),
            "routes[0].mirror.max_connections: must be between 1 and 4096",
        ),
        (
            route(r#"{"cluster":"a","mirror":{"cluster":"b","shadow_host_suffix":"yes"}}"#),
            "routes[0].mirror.shadow_host_suffix",
        ),
        (
            route(r#"{"cluster":"a","mirror":{"cluster":"b","percent":5}}"#),
            "unknown field",
        ),
        (
            route(r#"{"cluster":"a","mirror":"b"}"#),
            "routes[0].mirror: expected an object",
        ),
    ];
    for (input, want) in cases {
        match parse(&input) {
            Ok(_) => panic!("accepted {input}"),
            Err(e) => assert!(
                e.to_string().contains(want),
                "{input}\n  err = {e}\n  want it to mention {want:?}"
            ),
        }
    }
    // Different conditions on one path are not duplicates, nor is a plain
    // route beside a conditioned one with the same prefix.
    let ok = route(
        r#"{"cluster":"a","headers":[{"name":"x","exact":"1"}]},
           {"cluster":"b","headers":[{"name":"x","exact":"1"}],"methods":["GET"]},
           {"cluster":"b","headers":[{"name":"x","exact":"1","invert":true}]},
           {"cluster":"b","host":"a.com","headers":[{"name":"x","exact":"1"}]},
           {"cluster":"a"}"#,
    );
    assert_eq!(parse(&ok).unwrap().routes.len(), 5);
}

#[test]
fn errors_list_every_problem_with_its_path() {
    let err = parse(
        r#"{"listen":"x","routes":[{"cluster":"b","host":"a b"}],
            "clusters":[{"name":"a","endpoints":[{"address":"h:1","weight":0}]}]}"#,
    )
    .unwrap_err();
    let paths: Vec<_> = err.field_errors().iter().map(|e| e.path.as_str()).collect();
    assert_eq!(
        paths,
        [
            "listen",
            "clusters[0].endpoints[0].weight",
            "routes[0].host",
            "routes[0].cluster"
        ]
    );
    assert!(
        err.to_string()
            .starts_with("invalid configuration:\nlisten: ")
    );

    let err = parse(r#"{"clusters":[{"retry":{"retry_on":["503"]}}]}"#).unwrap_err();
    assert!(matches!(
        err,
        ConfigError::Decode {
            format: Format::Json,
            ..
        }
    ));
    assert_eq!(err.field_errors()[0].path, "clusters[0].retry.retry_on[0]");
    assert_eq!(
        err.to_string(),
        "invalid JSON: clusters[0].retry.retry_on[0]: expected an integer, found a string"
    );
    let err = parse("{\n\"listen\" ::80}").unwrap_err();
    assert!(matches!(err, ConfigError::Syntax { .. }));
    assert!(err.to_string().contains("line 2, column 11"), "{err}");
    assert!(err.field_errors().is_empty());
}

#[test]
fn caps_the_number_of_errors() {
    let endpoints = vec![r#"{"address":"bad"}"#; 40].join(",");
    let input = format!(
        r#"{{"listen":":80","routes":[{{"cluster":"a"}}],"clusters":[{{"name":"a","endpoints":[{endpoints}]}}]}}"#
    );
    let err = parse(&input).unwrap_err().to_string();
    assert!(err.contains("more errors)"), "{err}");
    assert_eq!(err.matches('\n').count(), limits::MAX_ERRORS + 1);
}

#[test]
fn enforces_size_and_count_limits() {
    let big = vec![b' '; limits::MAX_FILE_BYTES + 1];
    let err = Config::from_json(&big).unwrap_err();
    assert!(err.to_string().contains("larger"), "{err}");
    assert!(
        Config::from_toml(&big)
            .unwrap_err()
            .to_string()
            .contains("larger")
    );

    let dir = tempdir();
    let path = dir.join("big.json");
    std::fs::write(&path, vec![b' '; limits::MAX_FILE_BYTES + 10]).unwrap();
    let err = Config::load(&path).unwrap_err();
    assert!(err.to_string().contains("big.json is larger"), "{err}");
    let err = Config::load(dir.join("missing.json")).unwrap_err();
    assert!(matches!(err, ConfigError::Io { .. }));
    assert!(std::error::Error::source(&err).is_some());
    let ok = dir.join("ok.json");
    std::fs::write(&ok, FULL).unwrap();
    Config::load(&ok).unwrap();
    assert!(matches!(
        Config::load(&dir).unwrap_err(),
        ConfigError::Io { .. }
    ));

    let clusters: Vec<String> = (0..=limits::MAX_CLUSTERS)
        .map(|i| {
            format!(
                r#"{{"name":"c{}","endpoints":[{{"address":"h:1"}}]}}"#,
                "x".repeat(i % 3)
            )
        })
        .collect();
    let input = format!(
        r#"{{"listen":":80","routes":[{{"cluster":"c"}}],"clusters":[{}]}}"#,
        clusters.join(",")
    );
    let err = parse(&input).unwrap_err().to_string();
    assert!(err.contains("at most 256 clusters"), "{err}");

    let routes: Vec<String> = (0..=limits::MAX_ROUTES)
        .map(|i| format!(r#"{{"cluster":"a","path_prefix":"/{i}"}}"#))
        .collect();
    let input = format!(
        r#"{{"listen":":80","routes":[{}],"clusters":[{{"name":"a","endpoints":[{{"address":"h:1"}}]}}]}}"#,
        routes.join(",")
    );
    assert!(
        parse(&input)
            .unwrap_err()
            .to_string()
            .contains("at most 1024 routes")
    );

    let endpoints: Vec<String> = (0..=limits::MAX_ENDPOINTS)
        .map(|i| format!(r#"{{"address":"h:{}"}}"#, i + 1))
        .collect();
    let input = format!(
        r#"{{"listen":":80","routes":[{{"cluster":"a"}}],"clusters":[{{"name":"a","endpoints":[{}]}}]}}"#,
        endpoints.join(",")
    );
    assert!(
        parse(&input)
            .unwrap_err()
            .to_string()
            .contains("at most 1024 endpoints")
    );

    let proxies = vec![r#""10.0.0.1""#; limits::MAX_TRUSTED_PROXIES + 1].join(",");
    let input = MINIMAL.replacen('{', &format!(r#"{{"trusted_proxies":[{proxies}],"#), 1);
    assert!(
        parse(&input)
            .unwrap_err()
            .to_string()
            .contains("at most 64 entries")
    );
}

#[test]
fn parses_tls() {
    let pre = r#"{"listen":":443","routes":[{"cluster":"a"}],"clusters":[{"name":"a","endpoints":[{"address":"h:1"}]}],"tls":"#;
    let tls = |t: &str| parse(&format!("{pre}{t}}}"));

    let c = tls(r#"{"certificates":[{"cert_file":"a.crt","key_file":"a.key"}]}"#).unwrap();
    let t = c.tls.unwrap();
    assert_eq!(t.min_version, TlsVersion::Tls12);
    assert_eq!(t.handshake_timeout, defaults::HANDSHAKE_TIMEOUT);
    assert_eq!(
        t.max_concurrent_handshakes,
        defaults::MAX_CONCURRENT_HANDSHAKES
    );
    assert!(!t.strict_sni);
    let suites = t.cipher_suites.unwrap();
    assert_eq!(suites.len(), 6);
    assert!(suites.iter().all(|s| !s.name.contains("CBC")));
    assert_eq!(suites[0].id, 0xc02b);
    assert_eq!(t.certificates[0].server_names, None);

    let c = tls(
        r#"{"certificates":[{"cert_file":"/a.crt","key_file":"/a.key","server_names":["API.example.com","*.example.org"]}],
            "min_version":"1.2","cipher_policy":"compatible","handshake_timeout":"2s","max_concurrent_handshakes":10,"strict_sni":true}"#,
    )
    .unwrap();
    let t = c.tls.unwrap();
    assert_eq!(t.cipher_suites.as_ref().unwrap().len(), 10);
    assert_eq!(t.handshake_timeout, ms(2000));
    assert_eq!(t.max_concurrent_handshakes, 10);
    assert!(t.strict_sni);
    assert_eq!(
        t.certificates[0].server_names.as_deref().unwrap(),
        ["api.example.com", "*.example.org"]
    );

    let c = tls(
        r#"{"certificates":[{"cert_file":"a","key_file":"b"}],"cipher_suites":["TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256","TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256"]}"#,
    )
    .unwrap();
    let ids: Vec<u16> = c
        .tls
        .unwrap()
        .cipher_suites
        .unwrap()
        .iter()
        .map(|s| s.id)
        .collect();
    assert_eq!(ids, [0xcca8, 0xc02f]);

    let c =
        tls(r#"{"certificates":[{"cert_file":"a","key_file":"b"}],"min_version":"1.3"}"#).unwrap();
    let t = c.tls.unwrap();
    assert_eq!(t.min_version, TlsVersion::Tls13);
    assert_eq!(t.cipher_suites, None);

    let cert = r#""certificates":[{"cert_file":"a","key_file":"b"}]"#;
    let cases: Vec<(String, &str)> = vec![
        ("{}".into(), "tls.certificates: at least one certificate"),
        (r#"{"certificates":[{}]}"#.into(), "cert_file: is required"),
        (
            r#"{"certificates":[{"cert_file":"a"}]}"#.into(),
            "key_file: is required",
        ),
        (format!(r#"{{{cert},"min_version":"1.1"}}"#), "min_version"),
        (
            format!(r#"{{{cert},"cipher_policy":"weak"}}"#),
            "cipher_policy",
        ),
        (
            format!(r#"{{{cert},"cipher_suites":[]}}"#),
            "cipher_suites: must not be empty",
        ),
        (
            format!(r#"{{{cert},"cipher_suites":["x"]}}"#),
            "not a supported secure cipher suite",
        ),
        (
            format!(r#"{{{cert},"cipher_suites":["TLS_RSA_WITH_RC4_128_SHA"]}}"#),
            "not a supported secure",
        ),
        (
            format!(r#"{{{cert},"cipher_suites":["TLS_RSA_WITH_AES_128_GCM_SHA256"]}}"#),
            "not a supported secure",
        ),
        (
            format!(r#"{{{cert},"cipher_suites":["TLS_AES_128_GCM_SHA256"]}}"#),
            "TLS 1.3 suite",
        ),
        (
            format!(r#"{{{cert},"cipher_policy":"modern","cipher_suites":["x"]}}"#),
            "cannot be combined",
        ),
        (
            format!(r#"{{{cert},"min_version":"1.3","cipher_policy":"modern"}}"#),
            "not configurable",
        ),
        (
            format!(r#"{{{cert},"handshake_timeout":"10ms"}}"#),
            "handshake_timeout",
        ),
        (
            format!(r#"{{{cert},"handshake_timeout":"2m"}}"#),
            "handshake_timeout",
        ),
        (
            format!(r#"{{{cert},"max_concurrent_handshakes":0}}"#),
            "max_concurrent_handshakes",
        ),
        (
            r#"{"certificates":[{"cert_file":"a","key_file":"b","server_names":[]}]}"#.into(),
            "must not be empty",
        ),
        (
            r#"{"certificates":[{"cert_file":"a","key_file":"b","server_names":["*"]}]}"#.into(),
            "host name or *.suffix",
        ),
        (
            r#"{"certificates":[{"cert_file":"a","key_file":"b","server_names":["a:1"]}]}"#.into(),
            "host name or *.suffix",
        ),
        (
            r#"{"certificates":[{"cert_file":"a","key_file":"b","server_names":["*.*.a"]}]}"#
                .into(),
            "host name or *.suffix",
        ),
        (
            format!(
                r#"{{{cert},"cipher_suites":["TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256","TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256"]}}"#
            ),
            "duplicate cipher suite",
        ),
        (format!(r#"{{{cert},"ocsp":true}}"#), "unknown field"),
    ];
    for (input, want) in cases {
        match tls(&input) {
            Ok(_) => panic!("accepted tls {input}"),
            Err(e) => assert!(
                e.to_string().contains(want),
                "tls {input}\n  err = {e}\n  want it to mention {want:?}"
            ),
        }
    }

    let many = vec![r#"{"cert_file":"a","key_file":"b"}"#; limits::MAX_CERTIFICATES + 1].join(",");
    let err = tls(&format!(r#"{{"certificates":[{many}]}}"#)).unwrap_err();
    assert!(
        err.to_string().contains("at most 256 certificates"),
        "{err}"
    );
    let names = vec![r#""a.com""#; limits::MAX_SERVER_NAMES_PER_CERT + 1].join(",");
    let err = tls(&format!(
        r#"{{"certificates":[{{"cert_file":"a","key_file":"b","server_names":[{names}]}}]}}"#
    ))
    .unwrap_err();
    assert!(err.to_string().contains("at most 100 names"), "{err}");
}

#[test]
fn load_resolves_certificate_paths_like_go() {
    let dir = tempdir();
    let js = r#"{"listen":":443","routes":[{"cluster":"a"}],"clusters":[{"name":"a","endpoints":[{"address":"h:1"}]}],
        "tls":{"certificates":[{"cert_file":"certs/../certs/a.crt","key_file":"/abs/a.key"}]}}"#;
    let path = dir.join("steer.json");
    std::fs::write(&path, js).unwrap();
    let c = Config::load(&path).unwrap();
    let cert = &c.tls.as_ref().unwrap().certificates[0];
    assert_eq!(
        Path::new(&cert.cert_file),
        dir.join("certs").join("a.crt").as_path()
    );
    assert_eq!(cert.key_file, "/abs/a.key");

    // The same in TOML, and from a relative config path.
    let toml = "listen = ':443'\n[[routes]]\ncluster = 'a'\n[[clusters]]\nname = 'a'\nendpoints = [{address = 'h:1'}]\n\
                [tls]\ncertificates = [{cert_file = 'a.crt', key_file = 'b.key'}]\n";
    let path = dir.join("steer.toml");
    std::fs::write(&path, toml).unwrap();
    let c = Config::load(&path).unwrap();
    let cert = &c.tls.as_ref().unwrap().certificates[0];
    assert_eq!(Path::new(&cert.cert_file), dir.join("a.crt").as_path());
    let cwd = std::env::current_dir().unwrap();
    let rel = path.strip_prefix(&cwd).map(Path::to_path_buf).ok();
    if let Some(rel) = rel {
        let c = Config::load(&rel).unwrap();
        let cert = &c.tls.as_ref().unwrap().certificates[0];
        assert!(Path::new(&cert.cert_file).is_relative());
    }
}

/// Every example steer ships loads, and its TOML twin loads to the same
/// config.
#[test]
fn every_steer_example_loads_in_json_and_toml() {
    let mut seen = 0;
    for entry in std::fs::read_dir(steer_examples()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let json = Config::load(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let twin = fixtures().join(path.with_extension("toml").file_name().unwrap());
        let toml = Config::load(&twin).unwrap_or_else(|e| panic!("{}: {e}", twin.display()));
        assert_eq!(json, toml, "{}", path.display());
        seen += 1;
    }
    assert!(seen >= 3, "only {seen} examples");
}

#[test]
fn toml_errors_carry_field_paths() {
    let err = Config::from_toml(b"listen = ':80'\n[[clusters]]\nname = 'a'\nmax_requests = 1.0\n")
        .unwrap_err();
    assert!(matches!(
        err,
        ConfigError::Decode {
            format: Format::Toml,
            ..
        }
    ));
    assert_eq!(
        err.to_string(),
        "invalid TOML: clusters[0].max_requests: expected an integer, found 1.0"
    );
    let err =
        Config::from_toml(b"listen = ':80'\n[[clusters]]\nname = 'a'\ntimeout = 5\n").unwrap_err();
    assert_eq!(err.field_errors()[0].path, "clusters[0].timeout");
    let err = Config::from_toml(b"listen = ':80'\nextra = 1\n").unwrap_err();
    assert!(err.to_string().contains("unknown field \"extra\""), "{err}");
    let err = Config::from_toml(b"listen = 1979-05-27\n").unwrap_err();
    assert_eq!(err.field_errors()[0].path, "listen");
    let err = Config::from_toml(b"listen = \n").unwrap_err();
    assert!(err.to_string().starts_with("invalid TOML: "), "{err}");
    let err = Config::from_toml(b"listen = ':80'\n[[routes]]\ncluster = 'x'\n").unwrap_err();
    assert!(
        err.to_string()
            .contains("routes[0].cluster: unknown cluster"),
        "{err}"
    );
    assert_eq!(Format::from_path(Path::new("a/b.TOML")), Format::Toml);
    assert_eq!(Format::from_path(Path::new("a/b.conf")), Format::Json);
    assert_eq!(Format::from_path(Path::new("toml")), Format::Json);
}

/// Edge cases run through steer's own parser; ours must agree on each.
#[test]
fn agrees_with_steer_on_the_edge_case_corpus() {
    let corpus = std::fs::read_to_string(fixtures().join("steer_verdicts.txt")).unwrap();
    let mut checked = 0;
    let mut disagreements = Vec::new();
    for line in corpus.lines().filter(|l| !l.starts_with('#')) {
        let (verdict, hex) = line.split_once(' ').unwrap();
        let doc: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
            .collect();
        let ours = Config::from_json(&doc);
        if ours.is_ok() != (verdict == "accept") {
            disagreements.push(format!(
                "steer: {verdict}, ours: {:?}\n  {}",
                ours.err().map(|e| e.to_string()),
                String::from_utf8_lossy(&doc)
            ));
        }
        checked += 1;
    }
    assert!(checked > 200, "{checked}");
    assert!(disagreements.is_empty(), "{}", disagreements.join("\n"));
}

#[test]
fn ip_prefixes_match_addresses() {
    let c = parse(&MINIMAL.replacen(
        '{',
        r#"{"trusted_proxies":["10.0.0.0/8","fd00::/8","192.0.2.1","0.0.0.0/0"],"#,
        1,
    ))
    .unwrap();
    let p = &c.trusted_proxies;
    assert!(p[0].contains("10.1.2.3".parse().unwrap()));
    assert!(!p[0].contains("11.0.0.1".parse().unwrap()));
    assert!(!p[0].contains("::ffff:10.0.0.1".parse().unwrap()));
    assert!(p[1].contains("fd12::1".parse().unwrap()));
    assert!(!p[1].contains("10.0.0.1".parse().unwrap()));
    assert!(p[2].contains("192.0.2.1".parse().unwrap()));
    assert!(!p[2].contains("192.0.2.2".parse().unwrap()));
    assert_eq!((p[2].len(), p[2].is_empty()), (32, false));
    assert!(p[3].is_empty());
    assert!(p[3].contains("203.0.113.9".parse().unwrap()));
    assert_eq!(p[1].addr(), "fd00::".parse::<std::net::IpAddr>().unwrap());
}

#[test]
fn serializes_back_to_steer_json() {
    let c = parse(FULL).unwrap();
    let json = serde_json::to_value(&c).unwrap();
    assert_eq!(json["trusted_proxies"][0], "10.0.0.0/8");
    assert_eq!(json["clusters"][0]["policy"], "maglev");
    assert_eq!(json["clusters"][0]["connect_timeout"], "250ms");
    assert_eq!(
        json["clusters"][0]["outlier_detection"]["max_ejection_time"],
        "5m0s"
    );
    assert_eq!(json["clusters"][1]["timeout"], "15s");
    assert!(json.get("tls").is_none());
    assert_eq!(parse(&json.to_string()).unwrap(), c);

    let tls = MINIMAL.replacen(
        '{',
        r#"{"tls":{"certificates":[{"cert_file":"a","key_file":"b","server_names":["x.com"]}],"cipher_policy":"compatible"},"#,
        1,
    );
    let c = parse(&tls).unwrap();
    let json = serde_json::to_value(&c).unwrap();
    assert_eq!(json["tls"]["min_version"], "1.2");
    assert_eq!(
        json["tls"]["cipher_suites"][6],
        "TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA"
    );
    assert_eq!(parse(&json.to_string()).unwrap(), c);
    let c13 =
        parse(&tls.replace(r#""cipher_policy":"compatible""#, r#""min_version":"1.3""#)).unwrap();
    let json = serde_json::to_value(&c13).unwrap();
    assert!(json["tls"].get("cipher_suites").is_none());
    assert_eq!(parse(&json.to_string()).unwrap(), c13);
}

fn tempdir() -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "edgefront-config-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

// Generated configs: anything accepted serializes back to an equal config,
// and accepted configs satisfy what the proxy relies on. Each choice is
// valid most of the time, so that about half the documents are accepted
// and the rest exercise one or two rejections each.

/// Mostly `valid`, occasionally `invalid`.
fn mostly<T: std::fmt::Debug + Clone + 'static>(
    valid: impl Strategy<Value = T> + 'static,
    invalid: impl Strategy<Value = T> + 'static,
) -> BoxedStrategy<T> {
    prop_oneof![40 => valid, 1 => invalid].boxed()
}

/// A duration between `lo_ms` and `hi_ms`, in one of Go's spellings.
fn duration(lo_ms: u64, hi_ms: u64) -> BoxedStrategy<String> {
    mostly(
        (lo_ms..=hi_ms).prop_flat_map(|n| {
            prop_oneof![
                Just(format!("{n}ms")),
                Just(format!("{}us", n * 1000)),
                Just(if n % 1000 == 0 {
                    format!("{}s", n / 1000)
                } else {
                    format!("{}.{:03}s", n / 1000, n % 1000)
                }),
            ]
        }),
        prop_oneof![
            Just("-1s".to_owned()),
            Just("0".to_owned()),
            Just("2h".to_owned())
        ],
    )
}

fn opt<T: std::fmt::Debug + Clone + 'static>(
    s: impl Strategy<Value = T> + 'static,
) -> BoxedStrategy<Option<T>> {
    prop_oneof![Just(None), s.prop_map(Some)].boxed()
}

fn int(lo: i64, hi: i64) -> BoxedStrategy<i64> {
    mostly(lo..=hi, prop_oneof![Just(lo - 1), Just(hi + 1)])
}

fn field<T: serde::Serialize>(name: &str, v: &Option<T>) -> Option<String> {
    v.as_ref()
        .map(|v| format!("\"{name}\":{}", serde_json::to_string(v).unwrap()))
}

fn object(fields: Vec<Option<String>>) -> String {
    format!(
        "{{{}}}",
        fields.into_iter().flatten().collect::<Vec<_>>().join(",")
    )
}

fn endpoint(i: usize) -> BoxedStrategy<String> {
    (
        mostly(
            prop_oneof![
                Just(format!("h{i}.internal:80")),
                Just(format!("10.0.0.{}:8080", i + 1)),
                Just(format!("[fd00::{}]:443", i + 1)),
            ],
            prop_oneof![
                Just("h:0".to_owned()),
                Just("h".to_owned()),
                Just("h_1:1".to_owned())
            ],
        ),
        opt(int(1, 1000)),
        opt(int(0, 7)),
    )
        .prop_map(|(a, w, p)| {
            object(vec![
                Some(format!("\"address\":{a:?}")),
                field("weight", &w),
                field("priority", &p),
            ])
        })
        .boxed()
}

fn health() -> BoxedStrategy<String> {
    // Interval 1s to 5s, jitter and timeout at most 1s, so they fit.
    (
        mostly(Just("/healthz".to_owned()), Just("healthz".to_owned())),
        opt(duration(1000, 5000)),
        opt(duration(0, 1000)),
        opt(duration(1, 1000)),
        opt(int(1, 100)),
        opt(mostly(Just("health.internal"), Just("a b"))),
    )
        .prop_map(|(path, i, j, t, h, host)| {
            object(vec![
                Some(format!("\"path\":{path:?}")),
                field("interval", &i),
                field("jitter", &j),
                field("timeout", &t),
                field("healthy_threshold", &h),
                field("host", &host),
            ])
        })
        .boxed()
}

fn outlier() -> BoxedStrategy<String> {
    (
        opt(int(0, 1000)),
        opt(duration(10, 60_000)),
        opt(duration(1, 30_000)),
        opt(duration(30_000, 600_000)),
        opt(int(0, 100)),
        opt(mostly(0.1f64..10.0, Just(0.0))),
    )
        .prop_map(|(failures, interval, base, max, pct, factor)| {
            object(vec![
                field("consecutive_gateway_failures", &failures),
                field("interval", &interval),
                field("base_ejection_time", &base),
                field("max_ejection_time", &max),
                field("max_ejection_percent", &pct),
                field("success_rate_stdev_factor", &factor),
            ])
        })
        .boxed()
}

fn retry() -> BoxedStrategy<String> {
    (
        opt(int(0, 5)),
        opt(mostly(
            prop::sample::subsequence(vec![500i64, 502, 503, 504], 0..=4),
            Just(vec![404]),
        )),
        opt(duration(0, 500)),
        opt(duration(1, 100)),
        opt(duration(250, 1000)),
        opt(int(0, 1 << 20)),
        opt((
            opt(mostly(0.0f64..=1.0, Just(1.5))),
            opt(int(0, 100_000)),
            opt(mostly(
                (1u64..=60).prop_map(|s| format!("{s}s")),
                Just("1500ms".to_owned()),
            )),
        )),
    )
        .prop_map(|(n, on, per_try, base, max, body, budget)| {
            let budget = budget.map(|(ratio, min, window)| {
                object(vec![
                    field("ratio", &ratio),
                    field("min_per_second", &min),
                    field("window", &window),
                ])
            });
            object(vec![
                field("max_retries", &n),
                field("retry_on", &on),
                field("per_try_timeout", &per_try),
                field("backoff_base", &base),
                field("backoff_max", &max),
                field("max_body_bytes", &body),
                budget.map(|b| format!("\"budget\":{b}")),
            ])
        })
        .boxed()
}

fn cluster(name: &'static str) -> BoxedStrategy<String> {
    (
        (1usize..4).prop_flat_map(|n| (0..n).map(endpoint).collect::<Vec<_>>()),
        prop_oneof![
            Just((None, None)),
            Just((Some("round_robin"), None)),
            Just((Some("least_loaded"), None)),
            Just((Some("maglev"), Some("x-user-id"))),
            Just((Some("maglev"), Some("X-TENANT"))),
            Just((Some("maglev"), None)),
            Just((Some("random"), None)),
            Just((None, Some("x-user-id"))),
        ],
        opt(duration(1, 60_000)),
        opt(duration(1000, 3_600_000)),
        opt(int(1, 1_000_000)),
        opt(int(0, 100)),
        opt(health()),
        opt(outlier()),
        opt(retry()),
    )
        .prop_map(move |(eps, (policy, hash), ct, t, max, panic, h, o, r)| {
            object(vec![
                Some(format!("\"name\":{name:?}")),
                Some(format!("\"endpoints\":[{}]", eps.join(","))),
                field("policy", &policy),
                field("hash_header", &hash),
                field("connect_timeout", &ct),
                field("timeout", &t),
                field("max_requests", &max),
                field("panic_threshold_percent", &panic),
                h.map(|h| format!("\"health_check\":{h}")),
                o.map(|o| format!("\"outlier_detection\":{o}")),
                r.map(|r| format!("\"retry\":{r}")),
            ])
        })
        .boxed()
}

fn route(i: usize) -> BoxedStrategy<String> {
    (
        opt(mostly(
            prop_oneof![
                Just(format!("Host{i}.example.com")),
                Just(format!("*.h{i}.example.com")),
            ],
            Just("a.com:80".to_owned()),
        )),
        prop_oneof![
            6 => mostly(Just(format!("\"path_prefix\":\"/r{i}/\"")), Just("\"path_prefix\":\"/a/../b\"".to_owned())),
            1 => Just(format!("\"path\":\"/r{i}\"")),
            1 => mostly(Just(format!("\"path_regex\":\"/r{i}/[a-z]+\",\"ignore_case\":true")), Just("\"path_regex\":\"(\"".to_owned())),
        ],
        opt(prop_oneof![
            Just(r#""methods":["GET","POST"]"#.to_owned()),
            Just(r#""headers":[{"name":"X-Canary","exact":"1"},{"name":"x-b","present":true,"invert":true}]"#.to_owned()),
            Just(r#""query":[{"name":"v","range":{"start":1,"end":3}},{"name":"w","regex":"[0-9]+","missing_as_empty":true}]"#.to_owned()),
            Just(r#""headers":[{"name":"x","exact":"1","prefix":"2"}]"#.to_owned()),
        ]),
        prop_oneof![
            8 => mostly(Just("\"cluster\":\"a\"".to_owned()), Just("\"cluster\":\"missing\"".to_owned())),
            1 => (0u32..100, opt(prop_oneof![
                Just(r#"{"header":"X-User"}"#),
                Just(r#"{"cookie":"uid"}"#),
                Just(r#"{"client_address":true}"#),
                Just(r#"{}"#),
            ])).prop_map(|(w, cohort)| {
                let cohort = cohort.map(|c| format!(",\"cohort\":{c}")).unwrap_or_default();
                format!(r#""weighted_clusters":{{"clusters":[{{"name":"a","weight":{w}}}]{cohort},"salt":"s{w}"}}"#)
            }),
        ],
        opt(route_policy()),
        opt(prop_oneof![
            mostly(Just(r#""mirror":{"cluster":"a"}"#.to_owned()), Just(r#""mirror":{"cluster":"missing"}"#.to_owned())),
            (0u32..=1_000_001, 0u64..=70_000, 0u32..3).prop_map(|(sample, body, flight)| {
                format!(r#""mirror":{{"cluster":"a","sample_per_million":{sample},"max_body_bytes":{body},"timeout":"{}ms","max_in_flight":{flight},"max_connections":{},"shadow_host_suffix":{}}}"#, 1 + body % 2000, flight * 2, body % 2 == 0)
            }),
        ]),
    )
        .prop_map(|(host, path, conditions, cluster, policy, mirror)| {
            object(vec![field("host", &host), Some(path), conditions, Some(cluster), policy, mirror])
        })
        .boxed()
}

/// A route's timeout, retry override, header edits and host rewrite, some
/// of them out of range or naming headers a route may not touch.
fn route_policy() -> BoxedStrategy<String> {
    (
        opt(duration(0, 3_600_000)),
        opt((
            opt(int(0, 5)),
            opt(mostly(Just("[503,502]"), Just("[404]"))),
            opt(duration(0, 20_000)),
            opt(duration(1, 60_000)),
            opt(duration(1, 60_000)),
            opt(int(0, 16 << 20)),
        )),
        opt(prop_oneof![
            Just(r#"{"remove":["X-Secret"],"add":[{"name":"x-route","value":"r"},{"name":"x-env","value":"prod","action":"overwrite"}]}"#),
            Just(r#"{"add":[{"name":"x-a","value":"1","action":"add_if_absent"},{"name":"x-b","value":"","action":"overwrite_if_present"}]}"#),
            Just(r#"{"remove":["host"]}"#),
            Just(r#"{"add":[{"name":"x-a","value":"1","action":"prepend"}]}"#),
        ]),
        opt(prop_oneof![
            Just(r#"{"remove":["x-internal"]}"#),
            Just(r#"{"add":[{"name":"Content-Length","value":"0"}]}"#),
        ]),
        opt(prop_oneof![
            Just(r#"{"literal":"backend.internal:8080"}"#),
            Just(r#"{"header":"X-Upstream-Host"}"#),
            Just(r#"{"endpoint":true}"#),
            Just(r#"{"literal":"a@b"}"#),
            Just(r#"{}"#),
        ]),
    )
        .prop_map(|(timeout, retry, req, resp, host)| {
            let retry = retry.map(|(n, on, per_try, base, max, body)| {
                object(vec![
                    field("max_retries", &n),
                    on.map(|on| format!("\"retry_on\":{on}")),
                    field("per_try_timeout", &per_try),
                    field("backoff_base", &base),
                    field("backoff_max", &max),
                    field("max_body_bytes", &body),
                ])
            });
            let parts = vec![
                field("timeout", &timeout),
                retry.map(|r| format!("\"retry\":{r}")),
                req.map(|e| format!("\"request_headers\":{e}")),
                resp.map(|e| format!("\"response_headers\":{e}")),
                host.map(|h| format!("\"host_rewrite\":{h}")),
            ];
            let joined: Vec<String> = parts.into_iter().flatten().collect();
            if joined.is_empty() {
                "\"timeout\":\"0s\"".to_owned()
            } else {
                joined.join(",")
            }
        })
        .boxed()
}

fn tls() -> BoxedStrategy<String> {
    (
        prop_oneof![Just(None), Just(Some("1.2")), Just(Some("1.3"))],
        prop_oneof![
            4 => Just((None, None)),
            2 => Just((Some("compatible"), None)),
            2 => Just((None, Some(vec!["TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256", "TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA"]))),
            1 => Just((None, Some(vec!["TLS_AES_128_GCM_SHA256"]))),
        ],
        opt(mostly(
            Just(vec!["A.example.com", "*.b.org"]),
            Just(vec!["*"]),
        )),
        opt(duration(100, 60_000)),
        opt(int(1, 100_000)),
        any::<bool>(),
    )
        .prop_map(|(min, (policy, suites), names, handshake, max, strict)| {
            let cert = object(vec![
                Some("\"cert_file\":\"a.crt\",\"key_file\":\"a.key\"".to_owned()),
                field("server_names", &names),
            ]);
            object(vec![
                Some(format!("\"certificates\":[{cert}]")),
                field("min_version", &min),
                field("cipher_policy", &policy),
                field("cipher_suites", &suites),
                field("handshake_timeout", &handshake),
                field("max_concurrent_handshakes", &max),
                Some(format!("\"strict_sni\":{strict}")),
            ])
        })
        .boxed()
}

fn document() -> BoxedStrategy<String> {
    (
        mostly(
            prop_oneof![Just(":8080"), Just("127.0.0.1:0"), Just("[::1]:443")],
            Just("example.com:80"),
        ),
        opt(prop::sample::subsequence(
            vec!["10.0.0.0/8", "192.168.1.7", "fd00::/8", "::1"],
            0..=4,
        )),
        (1usize..4).prop_flat_map(|n| (0..n).map(route).collect::<Vec<_>>()),
        cluster("a"),
        opt(cluster("b")),
        opt(tls()),
    )
        .prop_map(|(listen, proxies, routes, a, b, tls)| {
            let clusters = [Some(a), b].into_iter().flatten().collect::<Vec<_>>();
            object(vec![
                Some(format!("\"listen\":{listen:?}")),
                field("trusted_proxies", &proxies),
                Some(format!("\"routes\":[{}]", routes.join(","))),
                Some(format!("\"clusters\":[{}]", clusters.join(","))),
                tls.map(|t| format!("\"tls\":{t}")),
            ])
        })
        .boxed()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2_000))]

    #[test]
    fn accepted_configs_round_trip_and_hold_invariants(doc in document()) {
        let Ok(c) = parse(&doc) else { return Ok(()) };
        let json = serde_json::to_string(&c).unwrap();
        prop_assert_eq!(&parse(&json).unwrap(), &c, "{}", json);

        let names: Vec<&str> = c.clusters.iter().map(|c| c.name.as_str()).collect();
        for cl in &c.clusters {
            prop_assert!(!cl.endpoints.is_empty() && cl.max_requests >= 1);
            for e in &cl.endpoints {
                prop_assert!((1..=limits::MAX_WEIGHT).contains(&e.weight));
                prop_assert!(e.priority <= limits::MAX_PRIORITY);
            }
            prop_assert_eq!(cl.policy == Policy::Maglev, cl.hash_header.is_some());
            if let Some(r) = &cl.retry {
                prop_assert!(!r.backoff_base.is_zero() && r.backoff_max >= r.backoff_base);
                prop_assert!(r.budget.window >= Duration::from_secs(1));
            }
            if let Some(h) = &cl.health_check {
                prop_assert!(!h.interval.is_zero() && h.timeout <= h.interval && h.healthy_threshold >= 1);
            }
            if let Some(o) = &cl.outlier_detection {
                prop_assert!(!o.base_ejection_time.is_zero() && o.max_ejection_time >= o.base_ejection_time);
            }
        }
        if let Some(t) = &c.tls {
            prop_assert!(!t.certificates.is_empty());
            prop_assert!(t.handshake_timeout >= limits::MIN_HANDSHAKE_TIMEOUT);
            prop_assert_eq!(t.min_version == TlsVersion::Tls13, t.cipher_suites.is_none());
            for cert in &t.certificates {
                if let Some(names) = &cert.server_names {
                    prop_assert!(!names.is_empty());
                    prop_assert!(names.iter().all(|n| n != "*" && *n == n.to_lowercase()));
                }
            }
        }
        for r in &c.routes {
            prop_assert!(!r.host.is_empty());
            prop_assert_eq!(r.cluster.is_empty(), r.weighted_clusters.is_some());
            let targets = r.targets();
            prop_assert!(!targets.is_empty() && targets.iter().any(|&(_, w)| w > 0));
            for (name, _) in targets {
                prop_assert!(names.contains(&name));
            }
            let paths = [&r.path_prefix, &r.path, &r.path_regex];
            prop_assert_eq!(paths.iter().filter(|p| !p.is_empty()).count(), 1);
            prop_assert!(r.path_prefix.is_empty() || r.path_prefix.starts_with('/'));
            prop_assert!(r.path.is_empty() || r.path.starts_with('/'));
            for h in &r.headers {
                prop_assert_eq!(&h.name, &h.name.to_lowercase());
            }
            if let Some(t) = r.timeout {
                prop_assert!(t <= limits::MAX_ROUTE_TIMEOUT);
            }
            for e in [&r.request_headers, &r.response_headers] {
                prop_assert!(e.remove.len() + e.add.len() <= limits::MAX_HEADER_EDITS);
                let names = e.remove.iter().chain(e.add.iter().map(|a| &a.name));
                for n in names {
                    prop_assert_eq!(n, &n.to_lowercase());
                    prop_assert!(!limits::PROTECTED_HEADERS.contains(&n.as_str()));
                }
            }
            // A route's retries over each of its clusters are retries a
            // cluster could have been given itself.
            for (name, _) in r.targets() {
                let cl = c.clusters.iter().find(|c| c.name == name).unwrap();
                let timeout = r.timeout.unwrap_or(cl.timeout);
                let retry = match &r.retry {
                    Some(o) => o.over(cl.retry.as_ref()),
                    None => cl.retry.clone(),
                };
                if let Some(rt) = retry {
                    prop_assert!(rt.max_retries <= limits::MAX_RETRIES);
                    prop_assert!(rt.backoff_max >= rt.backoff_base);
                    prop_assert!(rt.backoff_base >= limits::MIN_BACKOFF);
                    prop_assert!(timeout.is_zero() || rt.per_try_timeout <= timeout);
                    prop_assert!(rt.retry_on.iter().all(|s| (500..=599).contains(s)));
                }
            }
            if let Some(m) = &r.mirror {
                prop_assert!(names.contains(&m.cluster.as_str()));
                prop_assert!(m.sample_per_million <= 1_000_000);
                prop_assert!(m.max_body_bytes <= limits::MAX_MIRROR_BODY_BYTES);
                prop_assert!(!m.timeout.is_zero() && m.timeout <= limits::MAX_MIRROR_TIMEOUT);
                prop_assert!((1..=limits::MAX_MIRROR_IN_FLIGHT).contains(&m.max_in_flight));
            }
        }
    }

    /// Any bytes at all: an error or a config, never a panic.
    #[test]
    fn arbitrary_input_never_panics(
        doc in prop_oneof![
            prop::collection::vec(any::<u8>(), 0..256),
            (Just(FULL), 0usize..FULL.len(), any::<u8>()).prop_map(|(s, i, b)| {
                let mut v = s.as_bytes().to_vec();
                v[i] = b;
                v
            }),
        ]
    ) {
        let _ = Config::from_json(&doc);
        let _ = Config::from_toml(&doc);
    }
}

#[test]
fn messages_quote_values_the_way_go_does() {
    // steer wrote every quoted value with %q, which escapes DEL as \x7f, a
    // no-break space as   and keeps printable non-ASCII as it is.
    let err = parse(
        r#"{"listen":":80","routes":[{"path_prefix":"/a\u007f","cluster":"a"},{"path_prefix":"/a\u007f","cluster":"a"},
            {"cluster":"é \u0000"}],"clusters":[{"name":"a","endpoints":[{"address":"h:1"}]}]}"#,
    )
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        "invalid configuration:\n\
         routes[0].path_prefix: must not contain spaces, control characters, ?, #, % or backslashes\n\
         routes[1].path_prefix: must not contain spaces, control characters, ?, #, % or backslashes\n\
         routes[1]: duplicate route for host \"*\" and path_prefix \"/a\\x7f\"\n\
         routes[2].cluster: unknown cluster \"é\\u00a0\\x00\""
    );
}

#[test]
fn parses_http2() {
    let with = |h2: &str| {
        format!(
            r#"{{"listen":":80","http2":{h2},"routes":[{{"cluster":"a"}}],"clusters":[{{"name":"a","endpoints":[{{"address":"h:1"}}]}}]}}"#
        )
    };
    assert_eq!(parse(MINIMAL).unwrap().http2, None);
    let d = parse(&with("{}")).unwrap().http2.unwrap();
    assert_eq!(d, edgefront_core::config::Http2::default());
    assert_eq!(
        d.max_concurrent_streams,
        defaults::H2_MAX_CONCURRENT_STREAMS
    );
    assert!(!d.cleartext);
    let set = parse(&with(
        r#"{"max_concurrent_streams":1000,"initial_stream_window":65535,"initial_connection_window":2147483647,
            "max_frame_size":16777215,"max_header_list_size":1024,"cleartext":true}"#,
    ))
    .unwrap()
    .http2
    .unwrap();
    assert_eq!(set.max_concurrent_streams, 1000);
    assert_eq!(set.initial_stream_window, 65_535);
    assert_eq!(set.initial_connection_window, (1 << 31) - 1);
    assert_eq!(set.max_frame_size, (1 << 24) - 1);
    assert_eq!(set.max_header_list_size, 1024);
    assert!(set.cleartext);
    for (h2, want) in [
        (
            r#"{"max_concurrent_streams":0}"#,
            "http2.max_concurrent_streams: must be between 1 and 10000",
        ),
        (
            r#"{"max_concurrent_streams":10001}"#,
            "http2.max_concurrent_streams",
        ),
        (
            r#"{"initial_stream_window":65534}"#,
            "http2.initial_stream_window: must be between 65535 and 2147483647",
        ),
        (
            r#"{"initial_connection_window":2147483648}"#,
            "http2.initial_connection_window",
        ),
        (
            r#"{"max_frame_size":16383}"#,
            "http2.max_frame_size: must be between 16384 and 16777215",
        ),
        (r#"{"max_frame_size":16777216}"#, "http2.max_frame_size"),
        (
            r#"{"max_header_list_size":1023}"#,
            "http2.max_header_list_size",
        ),
        (
            r#"{"initial_stream_window":2000000,"initial_connection_window":1000000}"#,
            "http2.initial_connection_window: must be at least initial_stream_window",
        ),
        (r#"{"window":1}"#, "unknown field"),
        (r#"{"cleartext":"yes"}"#, "http2.cleartext"),
    ] {
        let err = parse(&with(h2)).unwrap_err().to_string();
        assert!(err.contains(want), "{h2}: {err}");
    }
}

#[test]
fn parses_discovery() {
    use edgefront_core::config::{DeltaSource, Discovery, DiscoverySource, KubernetesSource};
    let with = |cluster: &str| {
        format!(
            r#"{{"listen":":80","routes":[{{"cluster":"a"}}],"clusters":[{{"name":"a"{cluster}}}]}}"#
        )
    };
    assert_eq!(parse(MINIMAL).unwrap().clusters[0].discovery, None);
    let all = parse(&with(
        r#","discovery":{"sources":[{"dns":"api.internal:8080"},{"srv":"_http._tcp.api.internal"},
            {"file":"/etc/edgefront/a.json"},
            {"kubernetes":{"namespace":"prod","service":"api","port":"http"}},
            {"kubernetes":{"namespace":"prod","service":"web","api_server":"https://10.0.0.1:6443",
              "ca_file":"/etc/k8s/ca.crt","token_file":"/etc/k8s/token"}},
            {"delta":{"url":"http://feed.internal:9000/v1/clusters/a"}},
            {"delta":{"url":"https://feed.internal:9443/v1","ca_file":"/ca.pem","token_file":"/t"}}],
            "dns_servers":["10.0.0.53:53","[fd00::53]:5353"]}"#,
    ))
    .unwrap();
    let c = &all.clusters[0];
    assert!(c.endpoints.is_empty());
    assert_eq!(
        c.discovery,
        Some(Discovery {
            sources: vec![
                DiscoverySource::Dns("api.internal:8080".into()),
                DiscoverySource::Srv("_http._tcp.api.internal".into()),
                DiscoverySource::File("/etc/edgefront/a.json".into()),
                DiscoverySource::Kubernetes(KubernetesSource {
                    namespace: "prod".into(),
                    service: "api".into(),
                    port: Some("http".into()),
                    api_server: None,
                    ca_file: None,
                    token_file: None,
                    cert_file: None,
                    key_file: None,
                }),
                DiscoverySource::Kubernetes(KubernetesSource {
                    namespace: "prod".into(),
                    service: "web".into(),
                    port: None,
                    api_server: Some("https://10.0.0.1:6443".into()),
                    ca_file: Some("/etc/k8s/ca.crt".into()),
                    token_file: Some("/etc/k8s/token".into()),
                    cert_file: None,
                    key_file: None,
                }),
                DiscoverySource::Delta(DeltaSource {
                    url: "http://feed.internal:9000/v1/clusters/a".into(),
                    ca_file: None,
                    token_file: None,
                }),
                DiscoverySource::Delta(DeltaSource {
                    url: "https://feed.internal:9443/v1".into(),
                    ca_file: Some("/ca.pem".into()),
                    token_file: Some("/t".into()),
                }),
            ],
            dns_servers: vec![
                "10.0.0.53:53".parse().unwrap(),
                "[fd00::53]:5353".parse().unwrap()
            ],
        })
    );
    // It writes back in the same schema and reads back equal.
    let json = serde_json::to_string(&all).unwrap();
    assert!(json.contains(r#"{"dns":"api.internal:8080"}"#), "{json}");
    assert_eq!(parse(&json).unwrap(), all);
    // Static endpoints may sit beside discovery.
    let both = parse(&with(
        r#","endpoints":[{"address":"h:1"}],"discovery":{"sources":[{"file":"/x.json"}]}"#,
    ))
    .unwrap();
    assert_eq!(both.clusters[0].endpoints.len(), 1);
    for (cluster, want) in [
        (
            "",
            "clusters[0].endpoints: at least one endpoint is required",
        ),
        (
            r#","discovery":{}"#,
            "clusters[0].discovery.sources: at least one source is required",
        ),
        (
            r#","discovery":{"sources":[{}]}"#,
            "clusters[0].discovery.sources[0]: must name exactly one of dns, srv, file, kubernetes or delta",
        ),
        (
            r#","discovery":{"sources":[{"dns":"a:1","file":"/x"}]}"#,
            "clusters[0].discovery.sources[0]: must name exactly one",
        ),
        (
            r#","discovery":{"sources":[{"dns":"api.internal"}]}"#,
            "clusters[0].discovery.sources[0].dns",
        ),
        (
            r#","discovery":{"sources":[{"dns":"api.internal:0"}]}"#,
            "clusters[0].discovery.sources[0].dns",
        ),
        (
            r#","discovery":{"sources":[{"srv":"bad name!"}]}"#,
            "clusters[0].discovery.sources[0].srv",
        ),
        (
            r#","discovery":{"sources":[{"kubernetes":{"namespace":"Prod","service":"api"}}]}"#,
            "clusters[0].discovery.sources[0].kubernetes.namespace",
        ),
        (
            r#","discovery":{"sources":[{"kubernetes":{"namespace":"prod"}}]}"#,
            "clusters[0].discovery.sources[0].kubernetes.service",
        ),
        (
            r#","discovery":{"sources":[{"kubernetes":{"namespace":"prod","service":"api","port":"HTTP_1"}}]}"#,
            "clusters[0].discovery.sources[0].kubernetes.port",
        ),
        (
            r#","discovery":{"sources":[{"kubernetes":{"namespace":"a","service":"b","token_file":"/t"}}]}"#,
            "clusters[0].discovery.sources[0].kubernetes.token_file: is only used with api_server",
        ),
        (
            r#","discovery":{"sources":[{"kubernetes":{"namespace":"a","service":"b","api_server":"https://k:6443"}}]}"#,
            "clusters[0].discovery.sources[0].kubernetes.ca_file: is required with an https:// api_server",
        ),
        (
            r#","discovery":{"sources":[{"kubernetes":{"namespace":"a","service":"b","api_server":"http://k:8001","token_file":"/t"}}]}"#,
            "clusters[0].discovery.sources[0].kubernetes.api_server: must be https:// to send a token",
        ),
        (
            r#","discovery":{"sources":[{"kubernetes":{"namespace":"a","service":"b","api_server":"https://k:6443/x","ca_file":"/c"}}]}"#,
            "clusters[0].discovery.sources[0].kubernetes.api_server",
        ),
        (
            r#","discovery":{"sources":[{"kubernetes":{"namespace":"a","service":"b","api_server":"https://k:6443","ca_file":"/c","cert_file":"/x"}}]}"#,
            "cert_file and key_file go together",
        ),
        (
            r#","discovery":{"sources":[{"delta":{"url":"ftp://feed:1/"}}]}"#,
            "clusters[0].discovery.sources[0].delta.url: \"ftp://feed:1/\" must be an http:// or https:// URL",
        ),
        (
            r#","discovery":{"sources":[{"delta":{"url":"http://user@feed:1/"}}]}"#,
            "must name host:port and no user",
        ),
        (
            r#","discovery":{"sources":[{"delta":{"url":"http://feed/"}}]}"#,
            "must name host:port and no user",
        ),
        (
            r#","discovery":{"sources":[{"delta":{"url":"https://feed:1/"}}]}"#,
            "clusters[0].discovery.sources[0].delta.ca_file: is required with an https:// url",
        ),
        (
            r#","discovery":{"sources":[{"delta":{"url":"http://feed:1/","token_file":"/t"}}]}"#,
            "clusters[0].discovery.sources[0].delta.url: must be https:// to send a token",
        ),
        (
            r#","discovery":{"sources":[{"file":"/x"},{"file":"/x"}]}"#,
            "clusters[0].discovery.sources[1]: is listed twice",
        ),
        (
            r#","discovery":{"sources":[{"file":"/x"}],"dns_servers":["10.0.0.53"]}"#,
            "clusters[0].discovery.dns_servers[0]: \"10.0.0.53\" is not ip:port",
        ),
        (
            r#","discovery":{"sources":[{"consul":"x"}]}"#,
            "unknown field",
        ),
    ] {
        let err = parse(&with(cluster)).unwrap_err().to_string();
        assert!(err.contains(want), "{cluster}: {err}");
    }
    let many: Vec<String> = (0..17).map(|i| format!(r#"{{"file":"/{i}"}}"#)).collect();
    let err = parse(&with(&format!(
        r#","discovery":{{"sources":[{}]}}"#,
        many.join(",")
    )))
    .unwrap_err()
    .to_string();
    assert!(err.contains("at most 16 sources"), "{err}");
}
