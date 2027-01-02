//! The proxy configuration, ported from steer's `internal/config`.
//!
//! steer's JSON files load unchanged, and the same schema can be written in
//! TOML. Parsing is strict: unknown fields, trailing data, out-of-range
//! values and dangling references are all rejected, and every problem is
//! reported with the path of the field it concerns, such as
//! `clusters[0].retry.backoff_max`. A [`Config`] returned without error has
//! every default applied.
//!
//! Acceptance is steer's, decision for decision, so that a file one accepts
//! the other accepts too. That covers the quirks of Go's JSON decoder (see
//! [`raw`]), Go's duration syntax and its address parsers (see [`go`]); the
//! differential test drives both with generated configs to keep it so.
//!
//! A `Config` serializes back into the same schema, with durations written
//! the way Go prints them (`"1m30s"`), and the result parses into an equal
//! `Config`.

pub mod go;
mod go_print;
pub mod loader;
mod node;
mod raw;
mod validate;

use std::fmt;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Serialize, Serializer};

/// Limits on the size of a configuration.
pub mod limits {
    use std::time::Duration;

    /// The largest configuration file, in bytes.
    pub const MAX_FILE_BYTES: usize = 1 << 20;
    pub const MAX_ROUTES: usize = 1024;
    pub const MAX_CLUSTERS: usize = 256;
    /// Per cluster.
    pub const MAX_ENDPOINTS: usize = 1024;
    /// The most endpoints discovery may give one cluster; a larger set
    /// is refused and the cluster keeps the one it has.
    pub const MAX_DISCOVERED_ENDPOINTS: usize = 200_000;
    /// Per cluster.
    pub const MAX_DISCOVERY_SOURCES: usize = 16;
    pub const MAX_PRIORITY: u8 = 7;
    pub const MAX_WEIGHT: u32 = 1000;
    pub const MAX_TRUSTED_PROXIES: usize = 64;
    pub const MAX_RETRIES: u32 = 5;
    pub const MAX_RETRY_BODY_BYTES: u64 = 16 << 20;
    pub const MAX_PATH_PREFIX_LEN: usize = 1024;
    /// Per route: methods, header conditions and query conditions each.
    pub const MAX_ROUTE_CONDITIONS: usize = 32;
    /// A header or query parameter name, a value pattern, or a path regex.
    pub const MAX_PATTERN_LEN: usize = 1024;
    /// The largest compiled regex program, in bytes: far above any route
    /// pattern and far below what would hurt a node.
    pub const MAX_REGEX_PROGRAM_BYTES: usize = 256 * 1024;
    /// Per weighted split.
    pub const MAX_WEIGHTED_CLUSTERS: usize = 256;
    /// One cluster's weight in a split: fine enough for a 0.0001% canary.
    pub const MAX_SPLIT_WEIGHT: u32 = 1_000_000;
    pub const MAX_SALT_LEN: usize = 256;
    /// The largest request body a route's mirror copies.
    pub const MAX_MIRROR_BODY_BYTES: u64 = 16 << 20;
    /// The most copies one route's mirror sends at once.
    pub const MAX_MIRROR_IN_FLIGHT: u32 = 65_536;
    /// The most HTTP/1.1 connections one route's mirror keeps to each
    /// shadow endpoint.
    pub const MAX_MIRROR_CONNECTIONS: u32 = 4_096;
    /// The longest a mirror's copy may take.
    pub const MAX_MIRROR_TIMEOUT: Duration = Duration::from_secs(60);
    /// The most copies a mirror's batch carries in one write.
    pub const MAX_MIRROR_BATCH: u32 = 256;
    /// The shortest and longest a mirror's batch waits for more copies:
    /// the runtime's timers tick in milliseconds.
    pub const MIN_MIRROR_BATCH_WINDOW: Duration = Duration::from_millis(1);
    pub const MAX_MIRROR_BATCH_WINDOW: Duration = Duration::from_millis(100);
    /// The longest route `timeout`, as for a cluster's.
    pub const MAX_ROUTE_TIMEOUT: Duration = Duration::from_secs(3600);
    /// The longest per-try timeout, for a cluster or a route.
    pub const MAX_PER_TRY_TIMEOUT: Duration = Duration::from_secs(3600);
    /// The shortest and longest retry backoff, for a cluster or a route.
    pub const MIN_BACKOFF: Duration = Duration::from_millis(1);
    pub const MAX_BACKOFF: Duration = Duration::from_secs(60);
    /// The most edits in one of a route's `request_headers` or
    /// `response_headers`, removals and additions together.
    pub const MAX_HEADER_EDITS: usize = 64;
    /// The longest value a route adds to a header.
    pub const MAX_HEADER_VALUE_LEN: usize = 8192;
    /// The headers a route may not edit: the hop-by-hop ones, `Host`
    /// (rewritten with `host_rewrite` instead) and `Content-Length`, so a
    /// route can neither break the message framing nor smuggle a second
    /// meaning past the next hop.
    pub const PROTECTED_HEADERS: [&str; 11] = [
        "connection",
        "proxy-connection",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "te",
        "trailer",
        "transfer-encoding",
        "upgrade",
        "host",
        "content-length",
    ];
    /// Validation stops listing problems after this many.
    pub const MAX_ERRORS: usize = 20;
    pub const MAX_CERTIFICATES: usize = 256;
    pub const MAX_SERVER_NAMES_PER_CERT: usize = 100;
    pub const MAX_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(60);
    pub const MIN_HANDSHAKE_TIMEOUT: Duration = Duration::from_millis(100);
    pub const MAX_CONCURRENT_HANDSHAKE_CAP: u32 = 100_000;
    pub const H2_MAX_CONCURRENT_STREAMS: i64 = 10_000;
    /// The largest flow-control window, 2^31 - 1 (RFC 9113 section 6.9.1).
    pub const H2_MAX_WINDOW: i64 = (1 << 31) - 1;
    /// The protocol's default window, the least a setting may be.
    pub const H2_MIN_WINDOW: i64 = 65_535;
    pub const H2_MAX_FRAME_SIZE: i64 = (1 << 24) - 1;
    pub const H2_MIN_FRAME_SIZE: i64 = 16_384;
    pub const H2_MAX_HEADER_LIST_SIZE: i64 = 1 << 20;
    pub const H2_MIN_HEADER_LIST_SIZE: i64 = 1024;
}

/// Values applied when a field is absent.
pub mod defaults {
    use std::time::Duration;

    pub const ADMIN_LISTEN: &str = "127.0.0.1:9901";
    pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
    pub const TIMEOUT: Duration = Duration::from_secs(15);
    pub const MAX_REQUESTS: u32 = 1024;
    pub const PANIC_THRESHOLD_PERCENT: u8 = 50;

    pub const HEALTH_INTERVAL: Duration = Duration::from_secs(5);
    pub const HEALTH_TIMEOUT: Duration = Duration::from_secs(1);
    pub const HEALTHY_AFTER: u32 = 2;
    pub const UNHEALTHY_AFTER: u32 = 2;

    pub const CONSECUTIVE_GATEWAY_FAILURES: u32 = 5;
    pub const OUTLIER_INTERVAL: Duration = Duration::from_secs(10);
    pub const BASE_EJECTION_TIME: Duration = Duration::from_secs(30);
    pub const MAX_EJECTION_TIME: Duration = Duration::from_secs(300);
    pub const MAX_EJECTION_PERCENT: u8 = 10;
    pub const SUCCESS_RATE_MINIMUM_HOSTS: u32 = 5;
    pub const SUCCESS_RATE_REQUEST_VOLUME: u32 = 100;
    pub const SUCCESS_RATE_STDEV_FACTOR: f64 = 1.9;

    pub const MAX_RETRIES: u32 = 2;
    pub const RETRY_ON: [u16; 3] = [502, 503, 504];
    pub const BACKOFF_BASE: Duration = Duration::from_millis(25);
    pub const BACKOFF_MAX: Duration = Duration::from_millis(250);
    pub const RETRY_BODY_BYTES: u64 = 64 << 10;

    /// A mirror copies every request whose body is at most 64 KiB, gives
    /// each copy a second, runs at most 256 copies at once over at most
    /// 128 HTTP/1.1 connections to each shadow endpoint and marks the
    /// copy's host with `-shadow`.
    pub const MIRROR_SAMPLE_PER_MILLION: u32 = 1_000_000;
    pub const MIRROR_BODY_BYTES: u64 = 64 << 10;
    pub const MIRROR_TIMEOUT: Duration = Duration::from_secs(1);
    pub const MIRROR_MAX_IN_FLIGHT: u32 = 256;
    pub const MIRROR_MAX_CONNECTIONS: u32 = 128;
    /// A mirror's `batch`, when given, gathers up to 8 copies to an
    /// endpoint for at most a millisecond.
    pub const MIRROR_MAX_BATCH: u32 = 8;
    pub const MIRROR_BATCH_WINDOW: Duration = Duration::from_millis(1);
    pub const BUDGET_RATIO: f64 = 0.2;
    pub const BUDGET_MIN_PER_SECOND: u32 = 10;
    pub const BUDGET_WINDOW: Duration = Duration::from_secs(10);

    pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
    pub const MAX_CONCURRENT_HANDSHAKES: u32 = 1024;

    /// HTTP/2: 100 streams, as RFC 9113 recommends as the least a server
    /// should allow, 1 MiB stream and 4 MiB connection windows, the
    /// protocol's smallest frames, and 64 KiB of headers, the HTTP/1.1
    /// listener's head limit.
    pub const H2_MAX_CONCURRENT_STREAMS: u32 = 100;
    pub const H2_STREAM_WINDOW: u32 = 1 << 20;
    pub const H2_CONNECTION_WINDOW: u32 = 4 << 20;
    pub const H2_MAX_FRAME_SIZE: u32 = 16_384;
    pub const H2_MAX_HEADER_LIST_SIZE: u32 = 64 << 10;
}

/// A validated configuration with defaults applied.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Config {
    pub listen: String,
    pub admin_listen: String,
    pub trusted_proxies: Vec<IpPrefix>,
    /// `None` serves plain HTTP.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tls: Option<Tls>,
    /// HTTP/2 towards clients: offered over ALPN on a TLS listener, and
    /// with prior knowledge on a cleartext one when `cleartext` is set.
    /// `None` serves HTTP/1.1 only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http2: Option<Http2>,
    pub routes: Vec<Route>,
    pub clusters: Vec<Cluster>,
}

/// The HTTP/2 settings a listener advertises (RFC 9113 section 6.5.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Http2 {
    /// `SETTINGS_MAX_CONCURRENT_STREAMS`: streams a client may open at once.
    pub max_concurrent_streams: u32,
    /// `SETTINGS_INITIAL_WINDOW_SIZE`: each stream's receive window.
    pub initial_stream_window: u32,
    /// The connection's receive window, raised with a `WINDOW_UPDATE` on
    /// stream 0 after the preface.
    pub initial_connection_window: u32,
    /// `SETTINGS_MAX_FRAME_SIZE`.
    pub max_frame_size: u32,
    /// `SETTINGS_MAX_HEADER_LIST_SIZE`: the largest decoded header list.
    pub max_header_list_size: u32,
    /// Also accept HTTP/2 with prior knowledge (h2c, RFC 9113 section
    /// 3.3) on a cleartext listener.
    pub cleartext: bool,
    /// Grow the receive windows to the measured bandwidth-delay product,
    /// from 65,535 bytes up to 16 MiB, instead of the two windows above.
    pub adaptive_window: bool,
}

impl Default for Http2 {
    fn default() -> Self {
        Http2 {
            max_concurrent_streams: defaults::H2_MAX_CONCURRENT_STREAMS,
            initial_stream_window: defaults::H2_STREAM_WINDOW,
            initial_connection_window: defaults::H2_CONNECTION_WINDOW,
            max_frame_size: defaults::H2_MAX_FRAME_SIZE,
            max_header_list_size: defaults::H2_MAX_HEADER_LIST_SIZE,
            cleartext: false,
            adaptive_window: false,
        }
    }
}

/// An IP network, such as `10.0.0.0/8`. The address has no bits set past
/// the prefix length. A single address is a prefix of its full length.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IpPrefix {
    addr: IpAddr,
    len: u8,
}

impl IpPrefix {
    /// The network address.
    pub fn addr(&self) -> IpAddr {
        self.addr
    }

    /// The prefix length in bits.
    pub fn len(&self) -> u8 {
        self.len
    }

    /// Whether this is `/0`, which every address of its family matches.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Whether `ip` is inside the network. As in Go's `netip`, an IPv4
    /// address is never inside an IPv6 network or the other way round, so
    /// `::ffff:10.0.0.1` is not in `10.0.0.0/8`.
    pub fn contains(&self, ip: IpAddr) -> bool {
        ip.is_ipv4() == self.addr.is_ipv4() && go::mask(ip, self.len) == self.addr
    }
}

impl std::str::FromStr for IpPrefix {
    type Err = String;

    /// Parses an entry of `trusted_proxies`: a CIDR without host bits, such
    /// as `10.0.0.0/8`, or a single address without a zone, with steer's
    /// error messages.
    fn from_str(s: &str) -> Result<Self, String> {
        validate::parse_trusted_prefix(s)
    }
}

impl fmt::Display for IpPrefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.addr, self.len)
    }
}

impl Serialize for IpPrefix {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// TLS termination on the proxy listener.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Tls {
    pub certificates: Vec<Certificate>,
    pub min_version: TlsVersion,
    /// The TLS 1.2 suites in preference order; `None` when the minimum is
    /// TLS 1.3, whose suites are fixed by the protocol and always enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cipher_suites: Option<Vec<CipherSuite>>,
    #[serde(serialize_with = "go_duration")]
    pub handshake_timeout: Duration,
    pub max_concurrent_handshakes: u32,
    /// Refuse handshakes whose server name matches no certificate (and
    /// handshakes without one) instead of answering with the first
    /// certificate.
    pub strict_sni: bool,
    /// OCSP stapling; on by default for every certificate whose chain has
    /// its issuer and whose leaf names an OCSP responder.
    #[serde(skip_serializing_if = "Ocsp::is_default")]
    pub ocsp: Ocsp,
    /// Ask clients for certificates and verify them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_auth: Option<ClientAuth>,
    /// Certificates issued and renewed automatically over ACME.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub acme: Option<Acme>,
}

/// How a listener gets certificates over ACME (RFC 8555).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Acme {
    /// The CA's directory URL, `https://`.
    pub directory: String,
    /// Contact addresses for the account, as `mailto:` URLs.
    pub contact: Vec<String>,
    /// The names one certificate is issued for; the first is its subject.
    pub domains: Vec<String>,
    pub challenge: AcmeChallenge,
    /// Where the account key, the account URL and the issued certificate
    /// and key are kept, each file at mode 0600.
    pub state_dir: String,
    /// The CAs the directory's own TLS certificate must chain to; by
    /// default the system's bundle.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ca_file: Option<String>,
    /// For `http-01`: the plain listener that answers the CA's requests,
    /// such as `:80`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_listen: Option<String>,
    /// For `dns-01`: the command run as `<command> set|clear <name>
    /// <value>` to publish and remove the TXT record.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dns_hook: Option<Vec<String>>,
}

/// The ACME challenge a listener answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum AcmeChallenge {
    #[serde(rename = "http-01")]
    Http01,
    #[serde(rename = "tls-alpn-01")]
    TlsAlpn01,
    #[serde(rename = "dns-01")]
    Dns01,
}

/// Client certificate verification on the listener.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ClientAuth {
    /// The CAs client certificates must chain to.
    pub ca_file: String,
    /// Refuse clients without a certificate; without it they are let in
    /// with no identity. On by default.
    pub required: bool,
}

/// OCSP stapling settings (`ocsp_stapling` and `ocsp_responder` in the
/// `tls` block).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ocsp {
    pub stapling: bool,
    /// An `http://` responder used instead of each certificate's own, as
    /// nginx's `ssl_stapling_responder`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub responder: Option<String>,
}

impl Default for Ocsp {
    fn default() -> Self {
        Ocsp {
            stapling: true,
            responder: None,
        }
    }
}

impl Ocsp {
    fn is_default(&self) -> bool {
        *self == Ocsp::default()
    }
}

/// The lowest TLS version the listener accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum TlsVersion {
    #[serde(rename = "1.2")]
    Tls12,
    #[serde(rename = "1.3")]
    Tls13,
}

/// A TLS 1.2 cipher suite by its IANA number and standard name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CipherSuite {
    pub id: u16,
    pub name: &'static str,
}

impl Serialize for CipherSuite {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name)
    }
}

/// A PEM certificate chain and its private key. Relative paths in a file
/// loaded with [`Config::load`] are resolved against the file's directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Certificate {
    pub cert_file: String,
    pub key_file: String,
    /// Lower-case names or `*.suffix` wildcards that override the names in
    /// the certificate's DNS SANs; `None` uses those.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_names: Option<Vec<String>>,
}

/// Sends requests for `host` whose path matches, and that meet every other
/// condition, to `cluster` or to one of `weighted_clusters`. `host` is `*`,
/// an exact lower-case name, or `*.suffix`.
///
/// The path condition is exactly one of `path_prefix` (`/` when none is
/// given), `path` (the whole path) and `path_regex` (the whole path matches
/// the regex); the other two are empty. A steer route has only `host`,
/// `path_prefix` and `cluster`, and the other fields serialize only when
/// set, so steer's files print back unchanged.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Route {
    pub host: String,
    pub path_prefix: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub path_regex: String,
    /// Compare the path ignoring ASCII case.
    #[serde(skip_serializing_if = "is_false")]
    pub ignore_case: bool,
    /// Request methods, compared case-sensitively; empty allows any.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub methods: Vec<String>,
    /// Conditions on request headers; header names are lower case.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<ValueMatch>,
    /// Conditions on query parameters, by their percent-decoded names.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub query: Vec<ValueMatch>,
    /// Empty exactly when `weighted_clusters` is set.
    pub cluster: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weighted_clusters: Option<WeightedClusters>,
    /// A copy of each sampled request goes to a shadow cluster too.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mirror: Option<Mirror>,
    /// The whole exchange's limit for this route, replacing its cluster's;
    /// zero means none.
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "opt_go_duration"
    )]
    pub timeout: Option<Duration>,
    /// Retry fields that replace the cluster's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry: Option<RetryOverride>,
    /// Edits to the request sent upstream.
    #[serde(skip_serializing_if = "HeaderEdits::is_empty")]
    pub request_headers: HeaderEdits,
    /// Edits to the response sent to the client.
    #[serde(skip_serializing_if = "HeaderEdits::is_empty")]
    pub response_headers: HeaderEdits,
    /// What the `Host` sent upstream becomes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host_rewrite: Option<HostRewrite>,
}

impl Route {
    /// Whether the route has a condition beyond its host and path prefix.
    pub fn has_conditions(&self) -> bool {
        !self.path.is_empty()
            || !self.path_regex.is_empty()
            || self.ignore_case
            || !self.methods.is_empty()
            || !self.headers.is_empty()
            || !self.query.is_empty()
    }

    /// Whether the route sets any policy of its own: a timeout, retries,
    /// header edits or a host rewrite.
    pub fn has_policy(&self) -> bool {
        self.timeout.is_some()
            || self.retry.is_some()
            || !self.request_headers.is_empty()
            || !self.response_headers.is_empty()
            || self.host_rewrite.is_some()
    }

    /// The clusters the route may send a request to, with their weights:
    /// `cluster` with weight 1, or every one of `weighted_clusters`.
    pub fn targets(&self) -> Vec<(&str, u32)> {
        match &self.weighted_clusters {
            Some(w) => w
                .clusters
                .iter()
                .map(|c| (c.name.as_str(), c.weight))
                .collect(),
            None => vec![(self.cluster.as_str(), 1)],
        }
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// A condition on one request header or query parameter.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ValueMatch {
    pub name: String,
    pub test: ValueTest,
    /// Fold ASCII case when comparing the value (string tests only).
    pub ignore_case: bool,
    /// Pass exactly when the test fails. A value or range test on a
    /// missing header or parameter still fails, unless
    /// `missing_as_empty` is set.
    pub invert: bool,
    /// Test a missing header or parameter as if it were sent empty.
    pub missing_as_empty: bool,
}

/// What a [`ValueMatch`] asks of its value.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ValueTest {
    Exact(String),
    Prefix(String),
    Suffix(String),
    Contains(String),
    /// The whole value matches the regex.
    Regex(String),
    /// The header or parameter is there, whatever its value.
    Present,
    /// The header or parameter is not there.
    Absent,
    /// The value is a decimal integer in `start..end`.
    Range {
        start: i64,
        end: i64,
    },
}

impl Serialize for ValueMatch {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        #[derive(Serialize)]
        struct Range {
            start: i64,
            end: i64,
        }
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("name", &self.name)?;
        match &self.test {
            ValueTest::Exact(v) => m.serialize_entry("exact", v)?,
            ValueTest::Prefix(v) => m.serialize_entry("prefix", v)?,
            ValueTest::Suffix(v) => m.serialize_entry("suffix", v)?,
            ValueTest::Contains(v) => m.serialize_entry("contains", v)?,
            ValueTest::Regex(v) => m.serialize_entry("regex", v)?,
            ValueTest::Present => m.serialize_entry("present", &true)?,
            ValueTest::Absent => m.serialize_entry("absent", &true)?,
            &ValueTest::Range { start, end } => {
                m.serialize_entry("range", &Range { start, end })?;
            }
        }
        for (key, set) in [
            ("ignore_case", self.ignore_case),
            ("invert", self.invert),
            ("missing_as_empty", self.missing_as_empty),
        ] {
            if set {
                m.serialize_entry(key, &true)?;
            }
        }
        m.end()
    }
}

/// A route's traffic shared between clusters by weight, as a canary
/// rollout does. Each cluster owns a share of buckets in list order; with
/// a `cohort` key a request's bucket is a salted hash of the key's value,
/// so a client stays on its cluster, and without one (or when a request
/// lacks the key) the bucket is drawn at random.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WeightedClusters {
    pub clusters: Vec<WeightedCluster>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cohort: Option<Cohort>,
    /// Mixed into the cohort hash, so splits with different salts draw
    /// independent cohorts.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub salt: String,
}

/// One cluster of a [`WeightedClusters`]; a weight may be zero (a canary
/// not started yet), but not every weight of a split.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WeightedCluster {
    pub name: String,
    pub weight: u32,
}

/// A route's traffic mirrored to a shadow cluster, as Envoy's
/// `request_mirror_policies` does: a sampled share of the route's requests
/// is copied, body included up to `max_body_bytes`, and sent to an
/// endpoint the shadow cluster's balancer picks, while the request itself
/// goes on to its own cluster. The copy's answer is read and thrown away,
/// and nothing it does, however slow or broken, reaches the client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Mirror {
    /// The shadow cluster.
    pub cluster: String,
    /// The share of requests copied, in millionths: 1,000,000 copies
    /// every one.
    pub sample_per_million: u32,
    /// A request whose body is longer is not copied, or has its copy
    /// abandoned once the body passes it.
    pub max_body_bytes: u64,
    /// How long one copy may take, to the end of the shadow's answer.
    #[serde(serialize_with = "go_duration")]
    pub timeout: Duration,
    /// The most copies sent at once; a request that finds them all
    /// running is not copied.
    pub max_in_flight: u32,
    /// The most HTTP/1.1 connections the copies hold to each shadow
    /// endpoint. They are the mirror's own, apart from the cluster's
    /// pool; a copy that finds them all busy is not sent, and a copy that
    /// runs out of time keeps its connection for the late answer instead
    /// of closing it. An HTTP/2 shadow multiplexes copies on the cluster's
    /// connections and cancels a late copy's stream instead.
    pub max_connections: u32,
    /// Append `-shadow` to the copy's host name, as Envoy does.
    pub shadow_host_suffix: bool,
    /// Copies to an HTTP/1.1 shadow gathered per endpoint and sent
    /// pipelined, several in one write; `None` sends each on its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch: Option<MirrorBatch>,
}

/// How a mirror gathers the copies to each HTTP/1.1 shadow endpoint: a
/// copy with no body joins the endpoint's open batch, which goes on one
/// connection, its copies pipelined in one write, once it holds
/// `max_batch` copies or `window` after its first. A `max_batch` of 1
/// gathers nothing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct MirrorBatch {
    pub max_batch: u32,
    #[serde(serialize_with = "go_duration")]
    pub window: Duration,
}

/// The retry fields a route replaces, as Envoy's route-level
/// `retry_policy`. `None` keeps the cluster's value, or the default a
/// cluster's empty `retry` block takes when the cluster has no retries.
/// The retry budget is always the cluster's.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RetryOverride {
    /// Zero turns retries off for the route.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_retries: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_on: Option<Vec<u16>>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "opt_go_duration"
    )]
    pub per_try_timeout: Option<Duration>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "opt_go_duration"
    )]
    pub backoff_base: Option<Duration>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        serialize_with = "opt_go_duration"
    )]
    pub backoff_max: Option<Duration>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_body_bytes: Option<u64>,
}

/// Headers a route removes and then adds, in order, as Envoy evaluates
/// `*_headers_to_remove` and `*_headers_to_add`. Names are lower case.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct HeaderEdits {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remove: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub add: Vec<HeaderAdd>,
}

impl HeaderEdits {
    /// Whether the edits change nothing.
    pub fn is_empty(&self) -> bool {
        self.remove.is_empty() && self.add.is_empty()
    }
}

/// One header a route adds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HeaderAdd {
    pub name: String,
    pub value: String,
    pub action: HeaderAction,
}

/// How an added header meets values already there, as Envoy's
/// `append_action`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HeaderAction {
    /// After any values already there.
    #[default]
    Append,
    /// In place of every value already there, or added.
    Overwrite,
    /// Only when the header is absent.
    AddIfAbsent,
    /// In place of the values, only when the header is present.
    OverwriteIfPresent,
}

impl HeaderAction {
    /// The action the configuration names, as its `action` field spells
    /// it.
    pub fn from_name(name: &str) -> Option<HeaderAction> {
        Some(match name {
            "append" => HeaderAction::Append,
            "overwrite" => HeaderAction::Overwrite,
            "add_if_absent" => HeaderAction::AddIfAbsent,
            "overwrite_if_present" => HeaderAction::OverwriteIfPresent,
            _ => return None,
        })
    }
}

/// What the `Host` a route sends upstream becomes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HostRewrite {
    /// A fixed authority (`host` or `host:port`), as Envoy's
    /// `host_rewrite_literal`.
    Literal(String),
    /// The value of a request header, by its lower-case name, when the
    /// request carries exactly one that is an authority, as Envoy's
    /// `host_rewrite_header`.
    Header(String),
    /// The address of the endpoint the request goes to, as Envoy's
    /// `auto_host_rewrite`.
    Endpoint,
}

impl Serialize for HostRewrite {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(Some(1))?;
        match self {
            HostRewrite::Literal(a) => m.serialize_entry("literal", a)?,
            HostRewrite::Header(h) => m.serialize_entry("header", h)?,
            HostRewrite::Endpoint => m.serialize_entry("endpoint", &true)?,
        }
        m.end()
    }
}

/// What keeps a client in its canary cohort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cohort {
    /// The first value of a request header, by its lower-case name.
    Header(String),
    /// The value of a cookie, by its case-sensitive name.
    Cookie(String),
    /// The client's address, as the forwarding headers resolve it.
    ClientAddress,
}

impl Serialize for Cohort {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeMap;
        let mut m = s.serialize_map(Some(1))?;
        match self {
            Cohort::Header(h) => m.serialize_entry("header", h)?,
            Cohort::Cookie(c) => m.serialize_entry("cookie", c)?,
            Cohort::ClientAddress => m.serialize_entry("client_address", &true)?,
        }
        m.end()
    }
}

/// A load-balancing policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    /// Smooth weighted round robin.
    RoundRobin,
    /// Power of two choices on in-flight requests times EWMA latency.
    LeastLoaded,
    /// Consistent hashing on a request header.
    Maglev,
}

/// A named group of endpoints and the policies used to reach them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Cluster {
    pub name: String,
    pub policy: Policy,
    /// The canonical header name hashed by [`Policy::Maglev`]; set exactly
    /// when the policy is Maglev.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash_header: Option<String>,
    pub endpoints: Vec<Endpoint>,
    #[serde(serialize_with = "go_duration")]
    pub connect_timeout: Duration,
    /// For the whole request; zero means none.
    #[serde(serialize_with = "go_duration")]
    pub timeout: Duration,
    pub max_requests: u32,
    /// Zero disables panic routing.
    pub panic_threshold_percent: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub health_check: Option<HealthCheck>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outlier_detection: Option<OutlierDetection>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry: Option<Retry>,
    /// Only clients whose certificate matches one of these reach the
    /// cluster: `spiffe://` IDs (exact, or a prefix ending in `/*`) and
    /// `dns:<name>` for a DNS name in the certificate. Needs
    /// `tls.client_auth`. `None` admits every client.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed_clients: Option<Vec<String>>,
    /// TLS, or mutual TLS, to the endpoints. `None` is plain HTTP.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tls: Option<UpstreamTls>,
    /// The HTTP version spoken to the endpoints.
    #[serde(skip_serializing_if = "UpstreamProtocol::is_default")]
    pub protocol: UpstreamProtocol,
    /// Where else endpoints come from. With discovery, `endpoints` may be
    /// empty; when it is not, the listed endpoints are one more source,
    /// after the discovered ones.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub discovery: Option<Discovery>,
}

/// A cluster's discovery sources (see `edgefront_proxy::discovery`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Discovery {
    /// In order: for an address several sources name, the first wins.
    pub sources: Vec<DiscoverySource>,
    /// The DNS servers `dns` and `srv` sources ask, as `ip:port`; the
    /// system's when empty.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dns_servers: Vec<std::net::SocketAddr>,
}

/// One discovery source. Each is written as an object with one key, such
/// as `{"dns": "api.internal:8080"}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DiscoverySource {
    /// A name's A and AAAA records, as `host:port`.
    Dns(String),
    /// A service's SRV records, such as `_http._tcp.api.internal`.
    Srv(String),
    /// A watched JSON file of endpoints.
    File(String),
    /// A Kubernetes Service's EndpointSlices.
    Kubernetes(KubernetesSource),
    /// A delta feed streamed over HTTP/2.
    Delta(DeltaSource),
}

/// A delta feed (see `edgefront_proxy::discovery::delta`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeltaSource {
    /// `http://host:port/path` or `https://host:port/path`.
    pub url: String,
    /// The CA the feed's certificate must chain to; required for https.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ca_file: Option<String>,
    /// A bearer token file, read for each connection; https only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_file: Option<String>,
}

/// The EndpointSlices of one Kubernetes Service.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct KubernetesSource {
    pub namespace: String,
    pub service: String,
    /// The port's name in the slices; the first port when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    /// The API server, `https://host:port` (or `http://` for a local
    /// proxy, with no credentials); the pod's own, with its service
    /// account, when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api_server: Option<String>,
    /// With `api_server`: the CA its certificate must chain to (required
    /// for https), a bearer token file, and a client certificate and key.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ca_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cert_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_file: Option<String>,
}

/// The HTTP version a cluster speaks to its endpoints.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UpstreamProtocol {
    /// HTTP/1.1 only, steer's behaviour.
    #[default]
    Http1,
    /// HTTP/2 only: with prior knowledge in cleartext, or `h2` over ALPN
    /// with TLS. An endpoint that does not speak it fails the attempt.
    Http2,
    /// HTTP/2 where the endpoint speaks it, HTTP/1.1 where it does not:
    /// `h2` and `http/1.1` offered over ALPN with TLS, or prior knowledge
    /// tried first in cleartext, with the endpoint downgraded to HTTP/1.1
    /// for a while after an HTTP/2 handshake fails.
    Auto,
}

impl UpstreamProtocol {
    pub fn is_default(&self) -> bool {
        *self == UpstreamProtocol::Http1
    }
}

/// TLS from the proxy to a cluster's endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpstreamTls {
    /// The CA bundle the endpoints' certificates must chain to; only these
    /// CAs are trusted, not the system's.
    pub ca_file: String,
    /// The name the certificates must carry and the SNI sent; by default
    /// each endpoint's host.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub server_name: Option<String>,
    /// A client certificate and key for mutual TLS.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cert_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key_file: Option<String>,
}

/// One upstream address, `host:port`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Endpoint {
    pub address: String,
    pub weight: u32,
    pub priority: u8,
}

/// Active HTTP health checking.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HealthCheck {
    pub path: String,
    /// The Host header of probes; empty uses the endpoint address.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub host: String,
    #[serde(serialize_with = "go_duration")]
    pub interval: Duration,
    #[serde(serialize_with = "go_duration")]
    pub jitter: Duration,
    #[serde(serialize_with = "go_duration")]
    pub timeout: Duration,
    pub healthy_threshold: u32,
    pub unhealthy_threshold: u32,
}

/// Passive, Envoy-style outlier ejection.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct OutlierDetection {
    /// Zero disables consecutive-failure ejection.
    pub consecutive_gateway_failures: u32,
    #[serde(serialize_with = "go_duration")]
    pub interval: Duration,
    #[serde(serialize_with = "go_duration")]
    pub base_ejection_time: Duration,
    #[serde(serialize_with = "go_duration")]
    pub max_ejection_time: Duration,
    pub max_ejection_percent: u8,
    /// Zero disables success-rate ejection.
    pub success_rate_minimum_hosts: u32,
    pub success_rate_request_volume: u32,
    pub success_rate_stdev_factor: f64,
}

/// Retries for a cluster.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Retry {
    pub max_retries: u32,
    pub retry_on: Vec<u16>,
    /// Time to response headers; zero means none.
    #[serde(serialize_with = "go_duration")]
    pub per_try_timeout: Duration,
    #[serde(serialize_with = "go_duration")]
    pub backoff_base: Duration,
    #[serde(serialize_with = "go_duration")]
    pub backoff_max: Duration,
    pub max_body_bytes: u64,
    pub budget: Budget,
}

impl Retry {
    /// The block a cluster gets when its config names `retry` with no
    /// fields: what a route turning retries on starts from.
    pub fn defaults() -> Retry {
        Retry {
            max_retries: defaults::MAX_RETRIES,
            retry_on: defaults::RETRY_ON.to_vec(),
            per_try_timeout: Duration::ZERO,
            backoff_base: defaults::BACKOFF_BASE,
            backoff_max: defaults::BACKOFF_MAX.max(defaults::BACKOFF_BASE),
            max_body_bytes: defaults::RETRY_BODY_BYTES,
            budget: Budget {
                ratio: defaults::BUDGET_RATIO,
                min_per_second: defaults::BUDGET_MIN_PER_SECOND,
                window: defaults::BUDGET_WINDOW,
            },
        }
    }
}

impl RetryOverride {
    /// `base` (a cluster's retries, or [`Retry::defaults`] for a cluster
    /// without) with these fields laid over it, or `None` when they turn
    /// retries off. A `backoff_base` with no `backoff_max` raises the cap
    /// to at least the base, as a cluster's block does. Ranges are not
    /// checked here: validation checks them field by field.
    pub fn over(&self, base: Option<&Retry>) -> Option<Retry> {
        let r = self.laid_over(base);
        (r.max_retries > 0).then_some(r)
    }

    /// [`RetryOverride::over`] before retries turned off are dropped:
    /// with `max_retries` zero, the settings turning them back on gives.
    pub fn laid_over(&self, base: Option<&Retry>) -> Retry {
        let mut r = base.cloned().unwrap_or_else(Retry::defaults);
        if let Some(n) = self.max_retries {
            r.max_retries = n;
        }
        if let Some(statuses) = &self.retry_on {
            r.retry_on.clone_from(statuses);
        }
        if let Some(d) = self.per_try_timeout {
            r.per_try_timeout = d;
        }
        if let Some(d) = self.backoff_base {
            r.backoff_base = d;
            if self.backoff_max.is_none() {
                r.backoff_max = r.backoff_max.max(d);
            }
        }
        if let Some(d) = self.backoff_max {
            r.backoff_max = d;
        }
        if let Some(n) = self.max_body_bytes {
            r.max_body_bytes = n;
        }
        r
    }
}

/// Limits retries to `ratio` of requests plus `min_per_second`, over
/// `window`.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Budget {
    pub ratio: f64,
    pub min_per_second: u32,
    #[serde(serialize_with = "go_duration")]
    pub window: Duration,
}

fn go_duration<S: Serializer>(d: &Duration, s: S) -> Result<S::Ok, S::Error> {
    // Validated durations are at most a day, far inside i64 nanoseconds.
    let nanos = i64::try_from(d.as_nanos()).unwrap_or(i64::MAX);
    s.serialize_str(&go::format_duration(nanos))
}

fn opt_go_duration<S: Serializer>(d: &Option<Duration>, s: S) -> Result<S::Ok, S::Error> {
    match d {
        Some(d) => go_duration(d, s),
        None => s.serialize_none(),
    }
}

/// The syntax of a configuration file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Json,
    Toml,
}

impl Format {
    /// TOML for a `.toml` file, JSON for anything else, as steer read every
    /// file as JSON.
    pub fn from_path(path: &Path) -> Format {
        match path.extension() {
            Some(ext) if ext.eq_ignore_ascii_case("toml") => Format::Toml,
            _ => Format::Json,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Format::Json => "JSON",
            Format::Toml => "TOML",
        }
    }
}

/// One problem found while validating, at a field path such as
/// `clusters[0].endpoints[2].address`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldError {
    pub path: String,
    pub message: String,
}

impl fmt::Display for FieldError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.path, self.message)
    }
}

/// Why a configuration was rejected.
#[derive(Debug)]
pub enum ConfigError {
    /// The file could not be read.
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// The input is larger than [`limits::MAX_FILE_BYTES`].
    TooLarge { path: Option<PathBuf> },
    /// The input is not well-formed JSON or TOML.
    Syntax { format: Format, message: String },
    /// A value has the wrong type, a field is unknown, or a duration does
    /// not parse.
    Decode { format: Format, error: FieldError },
    /// The document is well-formed but breaks the rules. At most
    /// [`limits::MAX_ERRORS`] problems are listed; `more` counts the rest.
    Invalid {
        errors: Vec<FieldError>,
        more: usize,
    },
}

impl ConfigError {
    /// The problems found by validation, if that is how it failed.
    pub fn field_errors(&self) -> &[FieldError] {
        match self {
            ConfigError::Invalid { errors, .. } => errors,
            ConfigError::Decode { error, .. } => std::slice::from_ref(error),
            _ => &[],
        }
    }
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Io { path, source } => write!(f, "reading {}: {source}", path.display()),
            ConfigError::TooLarge { path: Some(path) } => write!(
                f,
                "{} is larger than {} bytes",
                path.display(),
                limits::MAX_FILE_BYTES
            ),
            ConfigError::TooLarge { path: None } => write!(
                f,
                "configuration is larger than {} bytes",
                limits::MAX_FILE_BYTES
            ),
            ConfigError::Syntax { format, message } => {
                write!(f, "invalid {}: {message}", format.name())
            }
            ConfigError::Decode { format, error } => {
                write!(f, "invalid {}: {error}", format.name())
            }
            ConfigError::Invalid { errors, more } => {
                f.write_str("invalid configuration:")?;
                for e in errors {
                    write!(f, "\n{e}")?;
                }
                if *more > 0 {
                    write!(f, "\n({more} more errors)")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConfigError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

impl Config {
    /// Parses and validates a configuration in the given syntax.
    pub fn parse(data: &[u8], format: Format) -> Result<Config, ConfigError> {
        if data.len() > limits::MAX_FILE_BYTES {
            return Err(ConfigError::TooLarge { path: None });
        }
        let node = match format {
            Format::Json => node::parse_json(data),
            Format::Toml => node::parse_toml(data),
        }
        .map_err(|message| ConfigError::Syntax { format, message })?;
        let raw = raw::decode(&node).map_err(|e| ConfigError::Decode {
            format,
            error: FieldError {
                path: e.path,
                message: e.message,
            },
        })?;
        validate::validate(&raw)
    }

    /// Parses and validates a JSON configuration, as steer did.
    pub fn from_json(data: &[u8]) -> Result<Config, ConfigError> {
        Config::parse(data, Format::Json)
    }

    /// Parses and validates a TOML configuration.
    pub fn from_toml(data: &[u8]) -> Result<Config, ConfigError> {
        Config::parse(data, Format::Toml)
    }

    /// Reads, parses and validates the file at `path`, choosing the syntax
    /// by its extension. Relative certificate and key paths are resolved
    /// against the directory that holds the file, as `filepath.Join` does.
    pub fn load(path: impl AsRef<Path>) -> Result<Config, ConfigError> {
        use std::io::Read;

        let path = path.as_ref();
        let io = |source| ConfigError::Io {
            path: path.to_owned(),
            source,
        };
        let file = std::fs::File::open(path).map_err(io)?;
        let mut data = Vec::new();
        file.take(limits::MAX_FILE_BYTES as u64 + 1)
            .read_to_end(&mut data)
            .map_err(io)?;
        if data.len() > limits::MAX_FILE_BYTES {
            return Err(ConfigError::TooLarge {
                path: Some(path.to_owned()),
            });
        }
        let mut cfg = Config::parse(&data, Format::from_path(path))?;
        if let Some(tls) = &mut cfg.tls {
            let dir = path
                .to_str()
                .map(go::dir)
                .unwrap_or_else(|| path.parent().unwrap_or(Path::new("")).display().to_string());
            for cert in &mut tls.certificates {
                for file in [&mut cert.cert_file, &mut cert.key_file] {
                    if !file.starts_with('/') {
                        *file = go::join(&dir, file);
                    }
                }
            }
            if let Some(auth) = &mut tls.client_auth
                && !auth.ca_file.starts_with('/')
            {
                auth.ca_file = go::join(&dir, &auth.ca_file);
            }
            if let Some(acme) = &mut tls.acme {
                let files = std::iter::once(&mut acme.state_dir).chain(acme.ca_file.as_mut());
                for file in files {
                    if !file.starts_with('/') {
                        *file = go::join(&dir, file);
                    }
                }
            }
        }
        let dir = path
            .to_str()
            .map(go::dir)
            .unwrap_or_else(|| path.parent().unwrap_or(Path::new("")).display().to_string());
        for cluster in &mut cfg.clusters {
            let Some(t) = &mut cluster.tls else { continue };
            let files = std::iter::once(&mut t.ca_file)
                .chain(t.cert_file.as_mut())
                .chain(t.key_file.as_mut());
            for file in files {
                if !file.starts_with('/') {
                    *file = go::join(&dir, file);
                }
            }
        }
        Ok(cfg)
    }
}
