//! Decision service calls: Envoy's `ShouldRateLimit`
//! (`envoy.service.ratelimit.v3`) as the load generator sends it to a
//! rate limit service, for scenarios with `requests = "rls"`.
//!
//! Each call is a unary gRPC `POST` [`SHOULD_RATE_LIMIT`] whose one
//! message is a `RateLimitRequest` in the scenario's domain with one
//! descriptor of one entry, `<key>=<value>`: the request a proxy's global
//! rate limit filter makes for one client. The messages are encoded with
//! the limiter's own generated types, so the bytes are what Envoy sends.
//!
//! [`probe`] is the readiness check for such a target: one call on a fresh
//! HTTP/2 connection, which must answer with `grpc-status: 0` and a
//! decoded `RateLimitResponse` whose overall code is `OK`. So a target
//! that answers but does not decide (an empty body, `UNKNOWN`, a refusal
//! from a misread config) fails before any load is sent.

use std::net::SocketAddr;
use std::time::Duration;

use bytes::Bytes;
use edgefront_limiter::service::proto::envoy::extensions::common::ratelimit::v3::{
    RateLimitDescriptor, rate_limit_descriptor,
};
use edgefront_limiter::service::proto::envoy::service::ratelimit::v3::rate_limit_response::Code;
use edgefront_limiter::service::proto::envoy::service::ratelimit::v3::{
    RateLimitRequest, RateLimitResponse,
};
pub use edgefront_limiter::service::rls::SHOULD_RATE_LIMIT;
use http::uri::{Authority, Scheme};
use http::{HeaderValue, Method, Request, Uri, Version, header};
use http_body_util::{BodyExt, Full};
use hyper::client::conn::http2;
use hyper_util::rt::{TokioExecutor, TokioIo};
use prost::Message;
use tokio::net::TcpStream;

use crate::origin::grpc_frame;

/// The most a probe's answer may carry.
const MAX_ANSWER: usize = 1 << 16;

/// The `RateLimitRequest` for one client: `domain`, one descriptor with
/// the one entry `key=value`, and no `hits_addend` (one hit).
pub fn message(domain: &str, key: &str, value: &str) -> RateLimitRequest {
    RateLimitRequest {
        domain: domain.to_owned(),
        descriptors: vec![RateLimitDescriptor {
            entries: vec![rate_limit_descriptor::Entry {
                key: key.to_owned(),
                value: value.to_owned(),
            }],
            ..Default::default()
        }],
        hits_addend: 0,
    }
}

/// The unary call asking about `key=value` in `domain`, as the load
/// generator sends it.
pub fn request(domain: &str, key: &str, value: &str) -> Request<Full<Bytes>> {
    let body = grpc_frame(&message(domain, key, value).encode_to_vec());
    let mut request = Request::new(Full::new(body));
    *request.method_mut() = Method::POST;
    *request.uri_mut() = Uri::from_static(SHOULD_RATE_LIMIT);
    let headers = request.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/grpc"),
    );
    headers.insert(header::TE, HeaderValue::from_static("trailers"));
    request
}

/// The `RateLimitResponse` in a unary answer's body: one uncompressed
/// length-prefixed message and nothing after it.
pub fn decode(body: &[u8]) -> Result<RateLimitResponse, String> {
    let (&flag, rest) = body
        .split_first()
        .ok_or_else(|| "an empty answer".to_owned())?;
    if flag != 0 {
        return Err(format!("a message with flags {flag:#04x}"));
    }
    if rest.len() < 4 {
        return Err("a truncated message prefix".into());
    }
    let (len, message) = rest.split_at(4);
    let len = u32::from_be_bytes([len[0], len[1], len[2], len[3]]) as usize;
    if message.len() != len {
        return Err(format!("a {len}-byte message in {} bytes", message.len()));
    }
    RateLimitResponse::decode(message).map_err(|e| format!("an undecodable answer: {e}"))
}

/// One call of `request` on a fresh prior-knowledge HTTP/2 connection to
/// `addr`, within `timeout`: the decoded answer, which must have
/// `grpc-status: 0` and overall code `OK`.
pub async fn call(
    addr: SocketAddr,
    request: Request<Full<Bytes>>,
    timeout: Duration,
) -> Result<RateLimitResponse, String> {
    match tokio::time::timeout(timeout, exchange(addr, request)).await {
        Ok(result) => result,
        Err(_) => Err(format!("ShouldRateLimit: no answer within {timeout:?}")),
    }
}

async fn exchange(
    addr: SocketAddr,
    mut request: Request<Full<Bytes>>,
) -> Result<RateLimitResponse, String> {
    let stream = TcpStream::connect(addr)
        .await
        .map_err(|e| format!("connect to {addr}: {e}"))?;
    let _ = stream.set_nodelay(true);
    let (mut sender, connection) = http2::handshake(TokioExecutor::new(), TokioIo::new(stream))
        .await
        .map_err(|e| format!("HTTP/2 handshake with {addr}: {e}"))?;
    let connection = tokio::spawn(connection);
    let mut parts = http::uri::Parts::default();
    parts.scheme = Some(Scheme::HTTP);
    parts.authority =
        Some(Authority::try_from(addr.to_string().as_str()).map_err(|e| format!("{addr}: {e}"))?);
    parts.path_and_query = request.uri().path_and_query().cloned();
    *request.uri_mut() = Uri::from_parts(parts).map_err(|e| e.to_string())?;
    *request.version_mut() = Version::HTTP_2;
    let result = async {
        let response = sender
            .send_request(request)
            .await
            .map_err(|e| format!("ShouldRateLimit: {e}"))?;
        let status = response.status();
        let mut grpc_status = response.headers().get("grpc-status").cloned();
        let mut grpc_message = response.headers().get("grpc-message").cloned();
        let mut body = Vec::new();
        let mut incoming = response.into_body();
        while let Some(frame) = incoming.frame().await {
            let frame = frame.map_err(|e| format!("ShouldRateLimit: {e}"))?;
            if let Some(data) = frame.data_ref() {
                if body.len() + data.len() > MAX_ANSWER {
                    return Err(format!(
                        "ShouldRateLimit: an answer over {MAX_ANSWER} bytes"
                    ));
                }
                body.extend_from_slice(data);
            } else if let Some(trailers) = frame.trailers_ref() {
                if let Some(v) = trailers.get("grpc-status") {
                    grpc_status = Some(v.clone());
                }
                if let Some(v) = trailers.get("grpc-message") {
                    grpc_message = Some(v.clone());
                }
            }
        }
        if status != 200 {
            return Err(format!("ShouldRateLimit: HTTP {status}"));
        }
        match grpc_status.as_ref().map(HeaderValue::as_bytes) {
            Some(b"0") => {}
            other => {
                let code = other.map_or("none".into(), |v| String::from_utf8_lossy(v).into_owned());
                let message = grpc_message.as_ref().map_or(String::new(), |v| {
                    format!(": {}", String::from_utf8_lossy(v.as_bytes()))
                });
                return Err(format!("ShouldRateLimit: grpc-status {code}{message}"));
            }
        }
        let answer = decode(&body).map_err(|e| format!("ShouldRateLimit: {e}"))?;
        if answer.overall_code != Code::Ok as i32 {
            return Err(format!(
                "ShouldRateLimit: overall code {} where OK was expected",
                Code::try_from(answer.overall_code).map_or_else(
                    |_| answer.overall_code.to_string(),
                    |c| c.as_str_name().to_owned()
                )
            ));
        }
        Ok(answer)
    }
    .await;
    connection.abort();
    result
}

/// Calls `request` until it answers `OK` ([`call`]) or `within` runs out,
/// with the last error then.
pub async fn probe(
    addr: SocketAddr,
    request: impl Fn() -> Request<Full<Bytes>>,
    within: Duration,
) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + within;
    loop {
        let error = match call(addr, request(), Duration::from_secs(2)).await {
            Ok(_) => return Ok(()),
            Err(e) => e,
        };
        if tokio::time::Instant::now() >= deadline {
            return Err(error);
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use edgefront_core::config::Http2;
    use edgefront_core::h2::Settings;
    use edgefront_core::listener::{Handler, ServerLimits, serve};
    use edgefront_limiter::descriptor::{DescriptorConfig, DescriptorLimiter};
    use edgefront_limiter::service::rls::RateLimitService;
    use hyper::body::Incoming;

    struct Rls(RateLimitService);

    impl Handler for Rls {
        type Body = edgefront_limiter::service::Body;

        async fn call(
            self: Arc<Self>,
            req: http::Request<Incoming>,
            _: SocketAddr,
        ) -> http::Response<edgefront_limiter::service::Body> {
            self.0.call(req.map(tonic::body::Body::new)).await
        }
    }

    /// The service on a cleartext HTTP/2 listener, `bench` allowing each
    /// `remote_address` two calls an hour.
    async fn service() -> SocketAddr {
        let yaml = "domain: bench\ndescriptors:\n  - key: remote_address\n    rate_limit: {unit: hour, requests_per_unit: 2}\n";
        let cfg = DescriptorConfig::load(&[("bench.yaml", yaml)], false).unwrap();
        let svc = RateLimitService::new(Arc::new(DescriptorLimiter::new(cfg, 1024)));
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        let limits = ServerLimits {
            http2: Some(Settings::from(&Http2 {
                cleartext: true,
                ..Http2::default()
            })),
            ..ServerLimits::default()
        };
        tokio::spawn(serve(
            socket,
            Arc::new(Rls(svc)),
            limits,
            std::future::pending(),
        ));
        addr
    }

    #[test]
    fn the_message_is_one_descriptor_of_one_entry() {
        let m = message("bench", "remote_address", "k7");
        assert_eq!(m.domain, "bench");
        assert_eq!(m.descriptors.len(), 1);
        let e = &m.descriptors[0].entries;
        assert_eq!(
            (e[0].key.as_str(), e[0].value.as_str()),
            ("remote_address", "k7")
        );
        let r = request("bench", "remote_address", "k7");
        assert_eq!(r.method(), Method::POST);
        assert_eq!(r.uri().path(), SHOULD_RATE_LIMIT);
        assert_eq!(r.headers()[header::CONTENT_TYPE], "application/grpc");
    }

    #[test]
    fn decode_takes_exactly_one_message() {
        let answer = RateLimitResponse {
            overall_code: Code::Ok as i32,
            ..Default::default()
        };
        let frame = grpc_frame(&answer.encode_to_vec());
        assert_eq!(decode(&frame).unwrap(), answer);
        assert!(decode(&[]).is_err());
        assert!(decode(&[1, 0, 0, 0, 0]).is_err());
        assert!(decode(&[0, 0, 0]).is_err());
        let mut longer = frame.to_vec();
        longer.push(0);
        assert!(decode(&longer).is_err());
        // A field of wire type 7 does not exist.
        assert!(decode(&[0, 0, 0, 0, 1, 0x0f]).is_err());
    }

    #[tokio::test]
    async fn calls_are_decided_and_a_refusal_fails_the_probe() {
        let addr = service().await;
        let ask = || request("bench", "remote_address", "k1");
        let answer = call(addr, ask(), Duration::from_secs(5)).await.unwrap();
        assert_eq!(answer.overall_code, Code::Ok as i32);
        assert_eq!(answer.statuses.len(), 1);
        probe(addr, ask, Duration::from_secs(5)).await.unwrap();
        // The third call is over the limit.
        let err = call(addr, ask(), Duration::from_secs(5)).await.unwrap_err();
        assert!(err.contains("OVER_LIMIT"), "{err}");
        // A domain with no descriptors is still answered OK: no limit.
        call(addr, request("elsewhere", "a", "b"), Duration::from_secs(5))
            .await
            .unwrap();
        // An empty domain is refused by the service.
        let err = call(addr, request("", "a", "b"), Duration::from_secs(5))
            .await
            .unwrap_err();
        assert!(err.contains("grpc-status 3"), "{err}");
    }

    #[tokio::test]
    async fn a_probe_gives_up_with_the_last_error() {
        let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = socket.local_addr().unwrap();
        drop(socket);
        let err = probe(
            addr,
            || request("bench", "remote_address", "k1"),
            Duration::from_millis(300),
        )
        .await
        .unwrap_err();
        assert!(err.contains("connect to"), "{err}");
    }
}
