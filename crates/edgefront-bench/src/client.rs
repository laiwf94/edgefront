//! One-off HTTP/1.1 requests for the harness's own control traffic: the
//! origin's counters and a target's readiness. Load never goes through
//! here; it goes through [`crate::load`].

use std::net::SocketAddr;
use std::time::Duration;

use bytes::Bytes;
use http::{Request, header};
use http_body_util::{BodyExt, Empty};
use hyper::client::conn::http1;
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;

use crate::tls::TlsClient;

/// The most a control response may carry.
const MAX_BODY: usize = 1 << 20;

/// `GET path` on `addr` over a fresh connection, within `timeout`.
/// Returns the body of a 2xx response; anything else is an error naming
/// what went wrong.
pub async fn get(addr: SocketAddr, path: &str, timeout: Duration) -> Result<Bytes, String> {
    get_over(addr, path, timeout, None).await
}

/// Like [`get`], over TLS when `tls` is set.
pub async fn get_over(
    addr: SocketAddr,
    path: &str,
    timeout: Duration,
    tls: Option<&TlsClient>,
) -> Result<Bytes, String> {
    match tokio::time::timeout(timeout, exchange(addr, path, tls, MAX_BODY)).await {
        Ok(result) => result,
        Err(_) => Err(format!("GET {path}: no answer within {timeout:?}")),
    }
}

/// One request, refusing a body over `max_body` bytes: at once when its
/// `Content-Length` says so, else as soon as the bytes read pass it.
async fn exchange(
    addr: SocketAddr,
    path: &str,
    tls: Option<&TlsClient>,
    max_body: usize,
) -> Result<Bytes, String> {
    let stream = TcpStream::connect(addr)
        .await
        .map_err(|e| format!("connect to {addr}: {e}"))?;
    let handshake = |e: hyper::Error| format!("handshake with {addr}: {e}");
    let (mut sender, connection) = match tls {
        None => {
            let (sender, connection) = http1::handshake(TokioIo::new(stream))
                .await
                .map_err(handshake)?;
            (sender, tokio::spawn(connection))
        }
        Some(tls) => {
            let stream = tls
                .connect(stream)
                .await
                .map_err(|e| format!("tls handshake with {addr}: {e}"))?;
            let (sender, connection) = http1::handshake(TokioIo::new(stream))
                .await
                .map_err(handshake)?;
            (sender, tokio::spawn(connection))
        }
    };
    drop(connection);
    let request = Request::get(path)
        .header(header::HOST, addr.to_string())
        .body(Empty::<Bytes>::new())
        .map_err(|e| format!("GET {path}: {e}"))?;
    let response = sender
        .send_request(request)
        .await
        .map_err(|e| format!("GET {path}: {e}"))?;
    let status = response.status();
    let over = || format!("GET {path}: body over {max_body} bytes");
    let declared = response
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
    if declared.is_some_and(|n| n > max_body as u64) {
        return Err(over());
    }
    let mut body = response.into_body();
    let mut bytes = Vec::new();
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|e| format!("GET {path}: {e}"))?;
        if let Some(data) = frame.data_ref() {
            if bytes.len() + data.len() > max_body {
                return Err(over());
            }
            bytes.extend_from_slice(data);
        }
    }
    if !status.is_success() {
        return Err(format!("GET {path}: status {}", status.as_u16()));
    }
    Ok(Bytes::from(bytes))
}

/// Polls `GET path` on `addr` every 100 ms until it answers 2xx, for up to
/// `within`. Returns the last error when it never does.
pub async fn wait_ready(addr: SocketAddr, path: &str, within: Duration) -> Result<(), String> {
    wait_ready_over(addr, path, within, None).await
}

/// Like [`wait_ready`], over TLS when `tls` is set.
pub async fn wait_ready_over(
    addr: SocketAddr,
    path: &str,
    within: Duration,
    tls: Option<&TlsClient>,
) -> Result<(), String> {
    let deadline = tokio::time::Instant::now() + within;
    loop {
        let error = match get_over(addr, path, Duration::from_secs(2), tls).await {
            Ok(_) => return Ok(()),
            Err(e) => e,
        };
        if tokio::time::Instant::now() >= deadline {
            return Err(format!("not ready after {within:?}: {error}"));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::origin::Origin;
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn waits_until_a_server_answers() {
        // Nothing listens yet: the wait fails with the connect error.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener);
        let err = wait_ready(addr, "/x", Duration::from_millis(250))
            .await
            .unwrap_err();
        assert!(
            err.contains("not ready") && err.contains("connect"),
            "{err}"
        );

        let origin = Origin::bind("127.0.0.1:0".parse().unwrap()).await.unwrap();
        wait_ready(origin.addr(), "/__origin/healthz", Duration::from_secs(5))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn refuses_huge_bodies_and_silent_servers() {
        let origin = Origin::bind("127.0.0.1:0".parse().unwrap()).await.unwrap();
        // Refused on its Content-Length, before a byte of it is read.
        let err = get(origin.addr(), "/obj/2000000/k1", Duration::from_secs(5))
            .await
            .unwrap_err();
        assert_eq!(
            err,
            format!("GET /obj/2000000/k1: body over {MAX_BODY} bytes")
        );
        // At the limit, the whole body.
        let body = exchange(origin.addr(), "/obj/4096/k1", None, 4096)
            .await
            .unwrap();
        assert_eq!(body.len(), 4096);

        // A chunked body with no length is refused once it passes the
        // limit: 3,000 bytes against 2,048, in 1,000-byte chunks.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut head = [0u8; 1024];
            let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut head).await;
            let mut reply = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n".to_vec();
            for _ in 0..3 {
                reply.extend_from_slice(b"3e8\r\n");
                reply.extend_from_slice(&[b'x'; 1000]);
                reply.extend_from_slice(b"\r\n");
            }
            reply.extend_from_slice(b"0\r\n\r\n");
            let _ = stream.write_all(&reply).await;
        });
        let err = exchange(addr, "/chunked", None, 2048).await.unwrap_err();
        assert_eq!(err, "GET /chunked: body over 2048 bytes");

        // A server that accepts and never answers.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let hold = tokio::spawn(async move {
            let (_stream, _) = listener.accept().await.unwrap();
            tokio::time::sleep(Duration::from_secs(5)).await;
        });
        let err = get(addr, "/x", Duration::from_millis(100))
            .await
            .unwrap_err();
        assert!(err.contains("no answer"), "{err}");
        hold.abort();

        // A server that answers garbage.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = stream.write_all(b"nonsense\r\n\r\n").await;
        });
        let err = get(addr, "/x", Duration::from_secs(5)).await.unwrap_err();
        assert!(err.starts_with("GET /x"), "{err}");
    }
}
