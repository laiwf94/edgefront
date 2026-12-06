//! Envoy as the client: Envoy's global rate limit filter, in Docker, asks
//! edgefront's `ShouldRateLimit` about every request, and the test runs
//! envoyproxy/ratelimit's own integration scenarios against it
//! (`integration-test/scripts/` at the commit in
//! `tests/data/envoy_ratelimit/README.md`), asserting every request's
//! answer where the scripts check only some of them.
//!
//! Envoy runs the upstream `examples/envoy/proxy.yaml` with only its
//! cluster addresses changed, so the `ratelimit` cluster is edgefront's
//! listener on this host and `mock` and `multiservice` are two small
//! origins here answering as the upstream mock's two listeners do. The
//! service loads the upstream `examples/ratelimit/config/example.yaml`
//! whole, quota descriptors and metadata included, and returns dynamic
//! metadata as the upstream compose file's `RESPONSE_DYNAMIC_METADATA`
//! asks, which is how `multiservice-tokenquota.sh` picks its backend.
//!
//! The service's clock is the test's: it starts five seconds into a
//! minute and moves only when a scenario moves it, a whole minute at a
//! time where a script sleeps for its buckets, so a window never turns
//! over in the middle of a scenario and the reset Envoy reports is exact.
//! The scripts share one service in file order, as in the upstream run,
//! so what one leaves in a counter the next one sees.
//!
//! The handler records every call, so the quota scenarios also check the
//! second call Envoy makes when a stream ends, for the descriptors with
//! `apply_on_stream_done`, which debits what the first call only checked.

use std::net::SocketAddr;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::{Buf, Bytes};
use edgefront_core::config::Http2;
use edgefront_core::h2::Settings;
use edgefront_core::listener::{Handler, ServerLimits, serve};
use edgefront_limiter::descriptor::{DescriptorConfig, DescriptorLimiter};
use edgefront_limiter::service::proto::envoy::service::ratelimit::v3::RateLimitRequest;
use edgefront_limiter::service::rls::RateLimitService;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use prost::Message;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// The Envoy the benchmark's envoyproxy/ratelimit target runs
/// (`bench/targets/envoy-ratelimit/target.toml`).
const ENVOY: &str = "envoyproxy/envoy:v1.39.6@sha256:1fde8efee875e4e4f6a39a90fe49d9338e1caacce5762034ef9fb4bbb9ad6aed";

const DATA: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/data/envoy_ratelimit/integration"
);

fn docker(args: &[&str]) -> String {
    let out = Command::new("docker")
        .args(args)
        .output()
        .unwrap_or_else(|e| panic!("docker {args:?}: {e}; the Envoy test needs Docker"));
    assert!(
        out.status.success(),
        "docker {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// The host's address as a container on the default network reaches it,
/// from the Envoy image itself so no other image is pulled.
fn host_ip() -> String {
    docker(&[
        "run",
        "--rm",
        "--add-host=host.docker.internal:host-gateway",
        "--entrypoint",
        "getent",
        ENVOY,
        "hosts",
        "host.docker.internal",
    ])
    .split_whitespace()
    .next()
    .expect("host.docker.internal resolves")
    .to_owned()
}

/// One call's descriptors: each one's entries as `key=value` and its own
/// `hits_addend`, if it sets one.
type Call = Vec<(Vec<String>, Option<u64>)>;

/// edgefront's rate limit service, recording the calls it answers.
struct Rls {
    svc: RateLimitService,
    calls: AtomicUsize,
    log: std::sync::Mutex<Vec<Call>>,
}

impl Rls {
    /// The calls answered since the first `from`.
    fn since(&self, from: usize) -> Vec<Call> {
        self.log.lock().unwrap()[from..].to_vec()
    }
}

impl Handler for Rls {
    type Body = edgefront_limiter::service::Body;

    async fn call(
        self: Arc<Self>,
        req: http::Request<Incoming>,
        _: SocketAddr,
    ) -> http::Response<edgefront_limiter::service::Body> {
        let (parts, body) = req.into_parts();
        let bytes = body.collect().await.unwrap().to_bytes();
        // One uncompressed gRPC message: a flag byte, a length, the bytes.
        let mut frame = bytes.clone();
        assert_eq!(frame.get_u8(), 0, "uncompressed");
        let len = frame.get_u32() as usize;
        assert_eq!(frame.len(), len, "one message");
        let call: Call = RateLimitRequest::decode(frame)
            .unwrap()
            .descriptors
            .iter()
            .map(|d| {
                (
                    d.entries
                        .iter()
                        .map(|e| format!("{}={}", e.key, e.value))
                        .collect(),
                    d.hits_addend.map(|h| h.value),
                )
            })
            .collect();
        {
            // Counted once logged, under the log's lock, so a count read
            // always has its calls in the log.
            let mut log = self.log.lock().unwrap();
            log.push(call);
            self.calls.fetch_add(1, Ordering::SeqCst);
        }
        let body = tonic::body::Body::new(Full::new(bytes));
        self.svc.call(http::Request::from_parts(parts, body)).await
    }
}

/// One of the upstream mock's listeners: 200 and its greeting to anything.
struct Mock(&'static str);

impl Handler for Mock {
    type Body = Full<Bytes>;

    async fn call(
        self: Arc<Self>,
        _: http::Request<Incoming>,
        _: SocketAddr,
    ) -> http::Response<Full<Bytes>> {
        http::Response::new(Full::new(Bytes::from_static(self.0.as_bytes())))
    }
}

async fn listen<H: Handler>(handler: Arc<H>, h2: bool) -> u16 {
    // Every address, since Envoy reaches it through the Docker bridge.
    let socket = TcpListener::bind("0.0.0.0:0").await.unwrap();
    let port = socket.local_addr().unwrap().port();
    let limits = ServerLimits {
        http2: h2.then(|| {
            Settings::from(&Http2 {
                cleartext: true,
                ..Http2::default()
            })
        }),
        ..ServerLimits::default()
    };
    tokio::spawn(serve(socket, handler, limits, std::future::pending()));
    port
}

/// The upstream `example.yaml`, whole.
fn example_config() -> String {
    std::fs::read_to_string(format!("{DATA}/example.yaml")).unwrap()
}

/// The upstream `proxy.yaml` with its three clusters' addresses pointed at
/// this host: the service's `ratelimit:8081` and the mock's
/// `envoy-mock:9999` and `envoy-mock:10001`.
fn proxy_config(host: &str, rls: u16, mock1: u16, mock2: u16) -> String {
    let yaml = std::fs::read_to_string(format!("{DATA}/proxy.yaml")).unwrap();
    let mut out = yaml.clone();
    for (from, to) in [
        (("ratelimit", 8081), rls),
        (("envoy-mock", 9999), mock1),
        (("envoy-mock", 10001), mock2),
    ] {
        let (name, port) = from;
        let old = format!(
            "address: {name}\n{pad}port_value: {port}\n",
            pad = " ".repeat(pad_of(&yaml, name))
        );
        let n = out.matches(&old).count();
        assert!(n >= 1, "proxy.yaml has {old:?}");
        out = out.replace(
            &old,
            &format!(
                "address: {host}\n{pad}port_value: {to}\n",
                pad = " ".repeat(pad_of(&yaml, name))
            ),
        );
    }
    out
}

/// The indentation of the `port_value` line after `address: name`.
fn pad_of(yaml: &str, name: &str) -> usize {
    let at = yaml
        .find(&format!("address: {name}\n"))
        .unwrap_or_else(|| panic!("proxy.yaml names {name}"));
    let next = &yaml[at..].lines().nth(1).unwrap();
    next.len() - next.trim_start().len()
}

/// The Envoy container, removed when dropped.
struct Envoy {
    name: String,
    proxy: u16,
    admin: u16,
}

impl Drop for Envoy {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "-f", &self.name])
            .output();
    }
}

fn published(name: &str, port: u16) -> u16 {
    let out = docker(&["port", name, &format!("{port}/tcp")]);
    let first = out.lines().next().expect("a published port");
    first.rsplit(':').next().unwrap().parse().unwrap()
}

impl Envoy {
    /// Starts Envoy as the upstream compose file does (`--service-node
    /// proxy --service-cluster proxy --concurrency 1`) on `config`.
    fn start(config: &str) -> Envoy {
        let name = format!("efrls-envoy-{}", std::process::id());
        let file = std::env::temp_dir().join(format!("{name}.yaml"));
        std::fs::write(&file, config).unwrap();
        let _ = Command::new("docker").args(["rm", "-f", &name]).output();
        docker(&[
            "create",
            "--name",
            &name,
            "--add-host=host.docker.internal:host-gateway",
            "-p",
            "127.0.0.1::8888",
            "-p",
            "127.0.0.1::8001",
            ENVOY,
            "envoy",
            "--service-node",
            "proxy",
            "--service-cluster",
            "proxy",
            "--config-path",
            "/etc/envoy/envoy.yaml",
            "--concurrency",
            "1",
            "--log-level",
            "info",
        ]);
        let envoy = Envoy {
            name: name.clone(),
            proxy: 0,
            admin: 0,
        };
        docker(&[
            "cp",
            &file.display().to_string(),
            &format!("{name}:/etc/envoy/envoy.yaml"),
        ]);
        let _ = std::fs::remove_file(&file);
        docker(&["start", &name]);
        let mut envoy = envoy;
        envoy.proxy = published(&name, 8888);
        envoy.admin = published(&name, 8001);
        envoy
    }

    fn logs(&self) -> String {
        let out = Command::new("docker")
            .args(["logs", "--tail", "60", &self.name])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
    }

    /// Waits for the admin API to say `LIVE`.
    async fn ready(&self) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            if let Ok(r) = get(self.admin, "/ready", &[]).await
                && r.status == 200
            {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "Envoy did not start:\n{}",
                self.logs()
            );
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }

    /// A counter from the admin API's `/stats`. Envoy makes a filter's
    /// counter when it first counts, so one it never made is 0.
    async fn stat(&self, name: &str) -> u64 {
        let r = get(self.admin, &format!("/stats?filter=^{name}$"), &[])
            .await
            .unwrap();
        assert_eq!(r.status, 200, "{r:?}");
        r.body
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{name}: ")))
            .map_or(0, |v| v.trim().parse().unwrap())
    }
}

#[derive(Debug)]
struct Reply {
    status: u16,
    reason: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// One HTTP/1.1 request on its own connection, as each of the scripts'
/// `curl` calls is.
async fn get(port: u16, path: &str, headers: &[(&str, &str)]) -> std::io::Result<Reply> {
    let mut tcp = TcpStream::connect(("127.0.0.1", port)).await?;
    let mut req = format!("GET {path} HTTP/1.1\r\nHost: envoy-proxy\r\nConnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("\r\n");
    tcp.write_all(req.as_bytes()).await?;
    let mut raw = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), tcp.read_to_end(&mut raw))
        .await
        .map_err(|_| std::io::Error::other("no answer in 10 s"))??;
    let raw = String::from_utf8_lossy(&raw).into_owned();
    let (head, body) = raw
        .split_once("\r\n\r\n")
        .ok_or_else(|| std::io::Error::other(format!("no header end in {raw:?}")))?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or_default();
    let mut parts = status_line.splitn(3, ' ');
    let _version = parts.next();
    let status = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| std::io::Error::other(format!("bad status line {status_line:?}")))?;
    let reason = parts.next().unwrap_or_default().to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|l| l.split_once(':'))
        .map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let chunked = headers
        .iter()
        .any(|(k, v)| k == "transfer-encoding" && v.eq_ignore_ascii_case("chunked"));
    let body = if chunked {
        dechunk(body)?
    } else {
        body.to_owned()
    };
    Ok(Reply {
        status,
        reason,
        headers,
        body,
    })
}

/// A chunked body's data.
fn dechunk(mut rest: &str) -> std::io::Result<String> {
    let bad = |what: &str| std::io::Error::other(format!("bad chunked body: {what}"));
    let mut out = String::new();
    loop {
        let (size, after) = rest.split_once("\r\n").ok_or_else(|| bad("no size line"))?;
        let size = usize::from_str_radix(size.split(';').next().unwrap().trim(), 16)
            .map_err(|_| bad(size))?;
        if size == 0 {
            return Ok(out);
        }
        let data = after.get(..size).ok_or_else(|| bad("short chunk"))?;
        out.push_str(data);
        rest = after[size..]
            .strip_prefix("\r\n")
            .ok_or_else(|| bad("no chunk end"))?;
    }
}

/// The test's state: Envoy, the service's clock and the requests sent.
struct Run {
    envoy: Envoy,
    clock: Arc<AtomicU64>,
    sent: usize,
}

impl Run {
    /// Sends one request and asserts its status: 200 from the mock, or
    /// 429 from Envoy's filter on an `OVER_LIMIT` answer.
    async fn expect(
        &mut self,
        step: &str,
        path: &str,
        headers: &[(&str, &str)],
        status: u16,
    ) -> Reply {
        let from = (status == 200).then_some(1);
        self.expect_from(step, path, headers, from).await
    }

    /// Sends one request and asserts who answered: the mock's listener for
    /// service `n` with 200, or, for `None`, Envoy's filter with 429.
    async fn expect_from(
        &mut self,
        step: &str,
        path: &str,
        headers: &[(&str, &str)],
        service: Option<u8>,
    ) -> Reply {
        self.sent += 1;
        let r = get(self.envoy.proxy, path, headers)
            .await
            .unwrap_or_else(|e| panic!("{step}: {e}\n{}", self.envoy.logs()));
        match service {
            Some(n) => {
                assert_eq!(r.status, 200, "{step}: GET {path} {headers:?} got {r:?}");
                assert_eq!(r.body, format!("Hello World from Service {n}"), "{step}");
            }
            None => {
                assert_eq!(r.status, 429, "{step}: GET {path} {headers:?} got {r:?}");
                assert_eq!(r.reason, "Too Many Requests", "{step}");
            }
        }
        r
    }

    /// Asserts Envoy's draft-03 `X-RateLimit-*` headers, which it builds
    /// from the answer's closest descriptor: its `current_limit`,
    /// `limit_remaining` and `duration_until_reset`.
    fn quota(step: &str, r: &Reply, limit: u32, window: u64, remaining: u32, reset: u64) {
        assert_eq!(
            r.header("x-ratelimit-limit"),
            Some(&*format!("{limit}, {limit};w={window}")),
            "{step}: {r:?}"
        );
        assert_eq!(
            r.header("x-ratelimit-remaining"),
            Some(&*remaining.to_string()),
            "{step}: {r:?}"
        );
        assert_eq!(
            r.header("x-ratelimit-reset"),
            Some(&*reset.to_string()),
            "{step}: {r:?}"
        );
    }

    fn advance(&self, secs: u64) {
        self.clock.fetch_add(secs, Ordering::SeqCst);
    }
}

/// One descriptor of a call, as [`Rls`] records it.
fn d(entry: &str, hits: Option<u64>) -> (Vec<String>, Option<u64>) {
    (vec![entry.to_owned()], hits)
}

/// Waits for the calls Envoy makes when each stream ends, which it sends
/// after the response, so the next request sees what they counted.
async fn settle(rls: &Rls, want: usize) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while rls.calls.load(Ordering::SeqCst) < want {
        assert!(
            Instant::now() < deadline,
            "{} calls, waiting for {want}",
            rls.calls.load(Ordering::SeqCst)
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

const S1: &str = "service=service_1";
const S2: &str = "service=service_2";

/// `multiservice-tokenquota.sh`: (service: service_1) at 1 a minute and
/// (service: service_2) at 2, both in quota mode, checked with 0 hits on
/// the way in, and the service that answered debited with 1 when the
/// stream ends. The answer's metadata names the first service with quota
/// left, Envoy routes to it, and only when both are spent is the request
/// refused: two requests for service_1 and three for service_2.
async fn multiservice_tokenquota(run: &mut Run, rls: &Rls) {
    let check = vec![d(S1, Some(0)), d(S2, Some(0))];
    let from = rls.calls.load(Ordering::SeqCst);
    let mut want = Vec::new();
    for (n, service) in [(1, 1), (2, 1), (3, 2), (4, 2), (5, 2)] {
        let no = n.to_string();
        run.expect_from(
            &format!("multiservice {n}"),
            "/multiservice-tokenquota",
            &[("request-no", &no)],
            Some(service),
        )
        .await;
        want.push(check.clone());
        want.push(vec![d(&format!("service=service_{service}"), Some(1))]);
        settle(rls, from + want.len()).await;
    }
    run.expect_from(
        "multiservice 6",
        "/multiservice-tokenquota",
        &[("request-no", "6")],
        None,
    )
    .await;
    // Refused before any upstream was picked, so there is no locality to
    // debit and no second call.
    want.push(check.clone());
    run.advance(60);
    run.expect_from(
        "multiservice 7",
        "/multiservice-tokenquota",
        &[("request-no", "7")],
        Some(1),
    )
    .await;
    want.push(check.clone());
    want.push(vec![d(S1, Some(1))]);
    settle(rls, from + want.len()).await;
    assert_eq!(rls.since(from), want);
}

/// `quota.sh`: /quota debits both buckets, and is refused only when both
/// are spent. service_1 starts this minute at 1, from the last request of
/// `multiservice-tokenquota.sh`, so it is over from the first request on
/// while service_2 still serves; the third request spends service_2 too.
async fn quota(run: &mut Run, rls: &Rls) {
    let from = rls.calls.load(Ordering::SeqCst);
    for (i, status) in [200, 200, 429].into_iter().enumerate() {
        run.expect(&format!("quota {i}"), "/quota", &[], status)
            .await;
    }
    run.advance(60);
    run.expect("quota refreshed", "/quota", &[], 200).await;
    let both = vec![d(S1, None), d(S2, None)];
    assert_eq!(rls.since(from), vec![both; 4]);
}

/// `token-quota.sh`: /tokenquota checks (service: service_2) with 0 hits
/// and debits it by 1 when the stream ends, so three requests pass and
/// the fourth is refused. The script needs a fresh bucket, which the last
/// request of `quota.sh` debited; upstream it passes once that minute has
/// turned, so the clock moves a minute first.
async fn token_quota(run: &mut Run, rls: &Rls) {
    run.advance(60);
    let from = rls.calls.load(Ordering::SeqCst);
    let mut want = Vec::new();
    for (n, status) in [(1, 200), (2, 200), (3, 200), (4, 429)] {
        let no = n.to_string();
        run.expect(
            &format!("token quota {n}"),
            "/tokenquota",
            &[("request-no", &no)],
            status,
        )
        .await;
        want.push(vec![d(S2, Some(0))]);
        // The debit needs no upstream, so a refused stream is debited too.
        want.push(vec![d(S2, Some(1))]);
        settle(rls, from + want.len()).await;
    }
    run.advance(60);
    run.expect("token quota 5", "/tokenquota", &[("request-no", "5")], 200)
        .await;
    want.push(vec![d(S2, Some(0))]);
    want.push(vec![d(S2, Some(1))]);
    settle(rls, from + want.len()).await;
    assert_eq!(rls.since(from), want);
}

/// `replaces.sh`, every request of it.
async fn replaces(run: &mut Run) {
    let four = |dest| {
        [
            ("foo", "bkthomps"),
            ("bar", "banned"),
            ("source_cluster", "proxy"),
            ("destination_cluster", dest),
        ]
    };
    // (foo: *), (bar: banned) is banned_limit, 0 a minute.
    run.expect("banned", "/twoheader", &four("")[..2], 429)
        .await;
    // (source_cluster: proxy), (destination_cluster: mock) is 1 a minute
    // and replaces nothing, so the banned limit still refuses.
    run.expect("banned beside mock", "/fourheader", &four("mock"), 429)
        .await;
    // (destination_cluster: override) replaces banned_limit with 2 a
    // minute.
    for (i, status) in [200, 200, 429].into_iter().enumerate() {
        run.expect(
            &format!("override {i}"),
            "/fourheader",
            &four("override"),
            status,
        )
        .await;
    }

    // Replacing leaves the replaced limit counting on its own: (bar:
    // bkthomps) is 1 a minute, replaced by (destination_cluster:
    // bkthomps) at 2.
    let mine = |dest| {
        [
            ("foo", "my_foo"),
            ("bar", "bkthomps"),
            ("source_cluster", "proxy"),
            ("destination_cluster", dest),
            ("category", "account"),
        ]
    };
    for (i, status) in [200, 200, 429].into_iter().enumerate() {
        run.expect(
            &format!("replaces bkthomps {i}"),
            "/fourheader",
            &mine("bkthomps")[..4],
            status,
        )
        .await;
    }
    // (destination_cluster: not_bkthomps) has no limit, so (bar:
    // bkthomps) applies and has one request left.
    for (i, status) in [200, 429].into_iter().enumerate() {
        run.expect(
            &format!("not_bkthomps {i}"),
            "/fourheader",
            &mine("not_bkthomps")[..4],
            status,
        )
        .await;
    }
    run.expect("bkthomps spent", "/fourheader", &mine("bkthomps")[..4], 429)
        .await;

    // (category: account) at 4 a minute replaces both bkthomps and
    // fake_name.
    for (i, status) in [200, 200, 200, 200, 429].into_iter().enumerate() {
        run.expect(
            &format!("account {i}"),
            "/fiveheader",
            &mine("fake"),
            status,
        )
        .await;
    }
    // Each replaced limit still counts for requests that do not replace
    // it: foo_2 gets bkthomps' one request, foo_3 fake_name's two.
    let foo2 = [("foo", "foo_2"), ("bar", "bkthomps")];
    run.expect("foo_2 0", "/twoheader", &foo2, 200).await;
    run.expect("foo_2 1", "/twoheader", &foo2, 429).await;
    let foo3 = [
        ("foo", "foo_3"),
        ("bar", "bar_3"),
        ("source_cluster", "proxy"),
        ("destination_cluster", "fake"),
    ];
    for (i, status) in [200, 200, 429].into_iter().enumerate() {
        run.expect(&format!("foo_3 {i}"), "/fourheader", &foo3, status)
            .await;
    }
    run.expect("account spent", "/fiveheader", &mine("fake"), 429)
        .await;
}

/// `simple-get.sh`: the happy path.
async fn simple_get(run: &mut Run) {
    let r = run
        .expect(
            "simple get",
            "/twoheader",
            &[("foo", "test"), ("baz", "shady")],
            200,
        )
        .await;
    // (foo: *), (baz: shady): 3 a minute, 55 s into the minute.
    Run::quota("simple get", &r, 3, 60, 2, 55);
}

/// `trigger-ratelimit.sh`: (foo: *), (baz: not-so-shady) at 3 a minute.
async fn trigger_ratelimit(run: &mut Run) {
    let h = [("foo", "pelle"), ("baz", "not-so-shady")];
    for remaining in [2, 1, 0] {
        let r = run.expect("within the limit", "/twoheader", &h, 200).await;
        Run::quota("within the limit", &r, 3, 60, remaining, 55);
    }
    for i in 0..2 {
        let r = run
            .expect(&format!("over the limit {i}"), "/twoheader", &h, 429)
            .await;
        Run::quota("over the limit", &r, 3, 60, 0, 55);
    }
    // As the quota scripts wait a minute for their buckets: the next
    // window admits again.
    run.advance(60);
    let r = run.expect("next window", "/twoheader", &h, 200).await;
    Run::quota("next window", &r, 3, 60, 2, 55);
}

/// `trigger-shadow-mode-key.sh`: (foo: *), (baz: shady) at 3 a minute in
/// shadow mode, so nothing is refused, and the sixth request shows none
/// left. The script means to check that remaining is 0 (its own message
/// says so) but compares a value that still ends in `\r`, so it passes
/// either way; this asserts the 0 the upstream service sends.
async fn trigger_shadow_mode_key(run: &mut Run) {
    let h = [("foo", "pelle"), ("baz", "shady")];
    for i in 0..6 {
        let r = run
            .expect(&format!("shadow {i}"), "/twoheader", &h, 200)
            .await;
        Run::quota("shadow", &r, 3, 60, 2u32.saturating_sub(i), 55);
    }
}

/// `value-included-in-stats-key-when-unspecified.sh`: (unspec: *) at 2 a
/// minute. The script's last check is a statsd counter of the upstream
/// service's, which this service does not export.
async fn value_included_when_unspecified(run: &mut Run) {
    let h = [("unspec", "unspecified_value")];
    run.expect("unspec 0", "/unspec", &h, 200).await;
    run.expect("unspec 1", "/unspec", &h, 200).await;
    run.expect("unspec 2", "/unspec", &h, 429).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn envoy_runs_the_upstream_integration_scenarios() {
    let config = example_config();
    let limiter = DescriptorLimiter::new(
        DescriptorConfig::load(&[("config/example.yaml", &config)], false).unwrap(),
        1 << 16,
    );
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let clock = Arc::new(AtomicU64::new(now / 60 * 60 + 5));
    let rls = Arc::new(Rls {
        svc: RateLimitService::new(Arc::new(limiter))
            .with_response_dynamic_metadata(true)
            .with_clock({
                let clock = clock.clone();
                move || clock.load(Ordering::SeqCst)
            }),
        calls: AtomicUsize::new(0),
        log: std::sync::Mutex::new(Vec::new()),
    });
    let rls_port = listen(rls.clone(), true).await;
    let mock1 = listen(Arc::new(Mock("Hello World from Service 1")), false).await;
    let mock2 = listen(Arc::new(Mock("Hello World from Service 2")), false).await;
    let host = tokio::task::spawn_blocking(host_ip).await.unwrap();
    let proxy = proxy_config(&host, rls_port, mock1, mock2);
    let envoy = tokio::task::spawn_blocking(move || Envoy::start(&proxy))
        .await
        .unwrap();
    envoy.ready().await;
    let mut run = Run {
        envoy,
        clock,
        sent: 0,
    };

    // The scripts in the order run-all.sh runs them, on one service.
    multiservice_tokenquota(&mut run, &rls).await;
    let multiservice = (run.sent, rls.calls.load(Ordering::SeqCst));
    quota(&mut run, &rls).await;
    replaces(&mut run).await;
    simple_get(&mut run).await;
    let before_token = (run.sent, rls.calls.load(Ordering::SeqCst));
    token_quota(&mut run, &rls).await;
    let token = (
        run.sent - before_token.0,
        rls.calls.load(Ordering::SeqCst) - before_token.1,
    );
    trigger_ratelimit(&mut run).await;
    trigger_shadow_mode_key(&mut run).await;
    value_included_when_unspecified(&mut run).await;

    // Every answer was the service's: one call per request, and one more
    // for each stream with a debit when it ends (6 of 7 multiservice
    // requests, all 5 token-quota ones), and Envoy saw no errors or
    // failures to allow past (the filter fails open here, as upstream
    // configures it, so a missed call would otherwise pass). The filter
    // counts its answers on the route's cluster.
    assert_eq!(run.sent, 54);
    assert_eq!(multiservice, (7, 13));
    assert_eq!(token, (5, 10));
    assert_eq!(rls.calls.load(Ordering::SeqCst), run.sent + 6 + 5);
    for cluster in ["mock", "multiservice"] {
        for stat in ["error", "failure_mode_allowed"] {
            let stat = format!("cluster.{cluster}.ratelimit.{stat}");
            assert_eq!(run.envoy.stat(&stat).await, 0, "{stat}");
        }
    }
    let stats = |cluster: &'static str| {
        let envoy = &run.envoy;
        async move {
            (
                envoy.stat(&format!("cluster.{cluster}.ratelimit.ok")).await,
                envoy
                    .stat(&format!("cluster.{cluster}.ratelimit.over_limit"))
                    .await,
            )
        }
    };
    // The 7 multiservice requests: 6 answered OK, 1 refused.
    assert_eq!(stats("multiservice").await, (6, 1));
    // Every other request is on mock: 13 refused by the scripts before
    // this task's, 1 by quota.sh and 1 by token-quota.sh.
    let mock = run.sent as u64 - 7;
    assert_eq!(stats("mock").await, (mock - 15, 15));
}
