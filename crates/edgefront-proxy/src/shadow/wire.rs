//! The HTTP/1.1 a copy speaks on one of the mirror's connections.
//!
//! A copy is one request and one answer that nobody reads, so it is sent
//! and read by the copy's own task: the head and as much of the body as
//! is ready go out in one write, and the answer is parsed from the
//! connection's buffer as it arrives. hyper's client took a second task
//! per connection, a channel between the two and a wake-up each way for
//! every copy; on a worker that also serves the primaries, that was most
//! of what a copy cost besides the kernel's write and read (#98).
//!
//! What it speaks is HTTP/1.1 as RFC 9112 frames it: the request goes
//! with the `Content-Length` or `Transfer-Encoding: chunked` its headers
//! give (chunked when it has a body and neither), and the answer is read
//! by its status, `Transfer-Encoding`, `Content-Length` or the close,
//! skipping interim (1xx) answers. A connection is kept for the next copy
//! only when the answer was read to its end, nothing followed it and
//! neither side asked to close.

use std::future::poll_fn;
use std::io;
use std::pin::Pin;
use std::task::{Context, Poll, Waker, ready};

use bytes::Bytes;
use edgefront_core::body::{Body, BoxError};
use edgefront_core::http1::ClientError;
use http::header::{CONNECTION, CONTENT_LENGTH, HOST, HeaderValue, TRANSFER_ENCODING};
use http::request::Parts;
use http::{HeaderMap, Method, StatusCode, Uri, Version};
use hyper::body::Body as HttpBody;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

/// The most header fields an answer's head may have, as hyper's client
/// allows.
const MAX_HEADERS: usize = 100;
/// The read buffer grows by this much when it is full.
const READ_CHUNK: usize = 8 << 10;
/// Request bytes gathered before they are written, when more of the body
/// is ready at once.
const WRITE_CHUNK: usize = 64 << 10;
/// The longest chunk-size line, extensions included.
const MAX_CHUNK_LINE: usize = 4 << 10;

/// A connection to a shadow endpoint, cleartext or TLS.
pub(super) enum Io {
    Tcp(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl AsyncRead for Io {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Io::Tcp(s) => Pin::new(s).poll_read(cx, buf),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Io {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Io::Tcp(s) => Pin::new(s).poll_write(cx, buf),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Io::Tcp(s) => Pin::new(s).poll_flush(cx),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Io::Tcp(s) => Pin::new(s).poll_shutdown(cx),
            Io::Tls(s) => Pin::new(s.as_mut()).poll_shutdown(cx),
        }
    }
}

/// How a request's body goes on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Framing {
    /// No body.
    Empty,
    /// Exactly this many bytes, as its `Content-Length` says.
    Length(u64),
    /// Chunked; `added` when the request did not say so and the head gets
    /// `Transfer-Encoding: chunked` from the writer.
    Chunked { added: bool },
}

impl Framing {
    /// The framing a request's `headers` give it, `ended` when its body
    /// is known to be empty. A transfer coding other than chunked last
    /// cannot be framed, nor can a `Content-Length` that is not one
    /// number.
    pub(super) fn of(headers: &HeaderMap, ended: bool) -> Result<Framing, ClientError> {
        if headers.contains_key(TRANSFER_ENCODING) {
            return if last_coding_is_chunked(headers) {
                Ok(Framing::Chunked { added: false })
            } else {
                Err(ClientError::Protocol)
            };
        }
        if let Some(n) = content_length(headers)? {
            return Ok(Framing::Length(n));
        }
        Ok(if ended {
            Framing::Empty
        } else {
            Framing::Chunked { added: true }
        })
    }
}

/// Whether the last transfer coding of `headers` is chunked.
fn last_coding_is_chunked(headers: &HeaderMap) -> bool {
    headers
        .get_all(TRANSFER_ENCODING)
        .iter()
        .next_back()
        .and_then(|v| v.as_bytes().rsplit(|&b| b == b',').next())
        .is_some_and(|c| c.trim_ascii().eq_ignore_ascii_case(b"chunked"))
}

/// The one length every `Content-Length` of `headers` gives, if any.
fn content_length(headers: &HeaderMap) -> Result<Option<u64>, ClientError> {
    one_length(
        headers
            .get_all(CONTENT_LENGTH)
            .iter()
            .map(HeaderValue::as_bytes),
    )
}

/// The one length every `Content-Length` value of `values` gives, if any.
fn one_length<'a>(values: impl Iterator<Item = &'a [u8]>) -> Result<Option<u64>, ClientError> {
    let mut length = None;
    for value in values {
        for part in value.split(|&b| b == b',') {
            let n = parse_decimal(part.trim_ascii()).ok_or(ClientError::Protocol)?;
            if length.is_some_and(|l| l != n) {
                return Err(ClientError::Protocol);
            }
            length = Some(n);
        }
    }
    Ok(length)
}

fn parse_decimal(digits: &[u8]) -> Option<u64> {
    if digits.is_empty() || digits.len() > 19 {
        return None;
    }
    digits.iter().try_fold(0u64, |n, &d| {
        d.is_ascii_digit().then(|| n * 10 + u64::from(d - b'0'))
    })
}

/// An answer's status line, parsed from the front of the buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Status {
    /// The head's length, its empty line included.
    len: usize,
    /// `HTTP/1.x`'s x.
    minor: u8,
    code: u16,
}

/// Why a head could not be parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeadError {
    /// More than [`MAX_HEADERS`] fields.
    TooMany,
    /// Not an HTTP/1.x status line and header fields.
    Invalid,
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

/// Token characters (RFC 9110, section 5.6.2), by byte.
const TCHAR: [bool; 256] = {
    let mut t = [false; 256];
    let mut i = 0;
    while i < 256 {
        let b = i as u8;
        t[i] = b.is_ascii_alphanumeric()
            || matches!(
                b,
                b'!' | b'#'
                    | b'$'
                    | b'%'
                    | b'&'
                    | b'\''
                    | b'*'
                    | b'+'
                    | b'-'
                    | b'.'
                    | b'^'
                    | b'_'
                    | b'`'
                    | b'|'
                    | b'~'
            );
        i += 1;
    }
    t
};

/// Characters of a field value or reason phrase, by byte: visible, a
/// space or a tab, or obs-text.
const TEXT: [bool; 256] = {
    let mut t = [false; 256];
    let mut i = 0;
    while i < 256 {
        let b = i as u8;
        t[i] = b == b'\t' || (b >= b' ' && b <= b'~') || b >= 0x80;
        i += 1;
    }
    t
};

/// A token character (RFC 9110, section 5.6.2).
fn is_tchar(b: u8) -> bool {
    TCHAR[usize::from(b)]
}

/// A character of a field value or reason phrase: visible, a space or a
/// tab, or obs-text.
fn is_text(b: u8) -> bool {
    TEXT[usize::from(b)]
}

/// The answer head at the front of `buf`, or `None` while its empty line
/// has not arrived. The status line is `HTTP/1.0` or `HTTP/1.1`, a
/// three-digit code and an optional reason; each field is a token, a
/// colon and a value, with lines ended by CRLF. Folded lines are refused,
/// as RFC 9112 lets a client do.
///
/// One pass over the head: each field is handed to `field`, name and
/// value (trimmed), as its line is checked, so the caller keeps only what
/// it needs of them and nothing is gathered or scanned twice. A line
/// already broken is refused at once, even before the head is complete;
/// while it is incomplete, `field` may have seen some of its fields, and
/// sees them again on the next call.
fn parse_head<'a>(
    buf: &'a [u8],
    mut field: impl FnMut(&'a [u8], &'a [u8]),
) -> Result<Option<Status>, HeadError> {
    const PREFIX: &[u8] = b"HTTP/1.";
    if !buf[..buf.len().min(PREFIX.len())].eq(&PREFIX[..buf.len().min(PREFIX.len())]) {
        return Err(HeadError::Invalid);
    }
    let mut pos = 0;
    let mut status = None;
    let mut fields = 0;
    loop {
        let rest = &buf[pos..];
        let Some(lf) = rest.iter().position(|&b| b == b'\n') else {
            return Ok(None);
        };
        // Lines end at CRLF only: a bare LF ends no line, and is allowed
        // in none, so the head is broken; a bare CR stays in its line,
        // where no status line, name or value allows it.
        if lf == 0 || rest[lf - 1] != b'\r' {
            return Err(HeadError::Invalid);
        }
        let line = &rest[..lf - 1];
        pos += lf + 1;
        let Some((minor, code)) = status else {
            status = Some(status_line(line)?);
            continue;
        };
        if line.is_empty() {
            return Ok(Some(Status {
                len: pos,
                minor,
                code,
            }));
        }
        let colon = line
            .iter()
            .position(|&b| b == b':')
            .ok_or(HeadError::Invalid)?;
        let (name, value) = (&line[..colon], line[colon + 1..].trim_ascii());
        if name.is_empty()
            || !name.iter().all(|&b| is_tchar(b))
            || !value.iter().all(|&b| is_text(b))
        {
            return Err(HeadError::Invalid);
        }
        if fields == MAX_HEADERS {
            return Err(HeadError::TooMany);
        }
        fields += 1;
        field(name, value);
    }
}

/// `HTTP/1.x`'s x and the code of a status line, CRLF left off.
fn status_line(line: &[u8]) -> Result<(u8, u16), HeadError> {
    match line {
        [
            b'H',
            b'T',
            b'T',
            b'P',
            b'/',
            b'1',
            b'.',
            m @ (b'0' | b'1'),
            b' ',
            a,
            b,
            c,
            rest @ ..,
        ] if [a, b, c].iter().all(|d| d.is_ascii_digit())
            && (rest.is_empty() || rest[0] == b' ' && rest.iter().all(|&b| is_text(b))) =>
        {
            let code = [a, b, c]
                .iter()
                .fold(0u16, |n, &&d| n * 10 + u16::from(d - b'0'));
            Ok((m - b'0', code))
        }
        _ => Err(HeadError::Invalid),
    }
}

/// What a copy needs of an answer's header fields, kept as
/// [`parse_head`] hands them over.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Fields<'a> {
    /// A `Connection` field lists `close`.
    close: bool,
    /// A `Connection` field lists `keep-alive`.
    keep_alive: bool,
    /// The last `Transfer-Encoding` field's value.
    codings: Option<&'a [u8]>,
    /// The one length every `Content-Length` gives so far, if any.
    length: Option<u64>,
    /// The `Content-Length` fields disagree, or one is not a number.
    bad_length: bool,
}

impl<'a> Fields<'a> {
    fn add(&mut self, name: &'a [u8], value: &'a [u8]) {
        if name.eq_ignore_ascii_case(CONTENT_LENGTH.as_str().as_bytes()) {
            match one_length(std::iter::once(value)) {
                Ok(Some(n)) if self.length.is_none_or(|l| l == n) => self.length = Some(n),
                _ => self.bad_length = true,
            }
        } else if name.eq_ignore_ascii_case(TRANSFER_ENCODING.as_str().as_bytes()) {
            self.codings = Some(value);
        } else if name.eq_ignore_ascii_case(CONNECTION.as_str().as_bytes()) {
            for t in value.split(|&b| b == b',') {
                let t = t.trim_ascii();
                self.close |= t.eq_ignore_ascii_case(b"close");
                self.keep_alive |= t.eq_ignore_ascii_case(b"keep-alive");
            }
        }
    }
}

/// The size of the chunk whose size line starts `buf`, and the line's
/// length with its CRLF, or `None` while the line has not all arrived. The
/// size is at most 16 hex digits; extensions after a `;` are skipped. `Err`
/// for anything else, or a line longer than [`MAX_CHUNK_LINE`].
pub(super) fn chunk_size(buf: &[u8]) -> Result<Option<(usize, u64)>, ()> {
    let Some(eol) = find(&buf[..buf.len().min(MAX_CHUNK_LINE + 2)], b"\r\n") else {
        let hex = buf.iter().take_while(|b| b.is_ascii_hexdigit()).count();
        // Only a line that could still end well is waited for.
        let waiting = buf.len() <= MAX_CHUNK_LINE
            && hex > 0
            && buf[hex..]
                .first()
                .is_none_or(|&b| matches!(b, b';' | b' ' | b'\t' | b'\r'));
        return if waiting || buf.is_empty() {
            Ok(None)
        } else {
            Err(())
        };
    };
    let line = &buf[..eol];
    let size = line
        .split(|&b| b == b';')
        .next()
        .unwrap_or(line)
        .trim_ascii_end();
    if size.is_empty() || size.len() > 16 || line.iter().any(|&b| b == b'\n' || b == b'\r') {
        return Err(());
    }
    let mut n = 0u64;
    for &d in size {
        let v = match d {
            b'0'..=b'9' => d - b'0',
            b'a'..=b'f' => d - b'a' + 10,
            b'A'..=b'F' => d - b'A' + 10,
            _ => return Err(()),
        };
        n = n << 4 | u64::from(v);
    }
    Ok(Some((eol + 2, n)))
}

/// Why an exchange failed.
#[derive(Debug)]
pub(super) enum Failed {
    /// The connection was gone before any of the answer arrived: closed
    /// or reset while the request was written or before the first byte
    /// came back. A kept connection the shadow closed while it was idle
    /// fails this way, and the request can go again on a new one if its
    /// body can.
    Stale,
    /// The shadow broke the exchange or answered with something that is
    /// not HTTP/1.1, or the request could not be framed.
    Wire(ClientError),
    /// The request's body failed; its error, as the body gave it.
    Body(BoxError),
}

/// An answer's head, as far as a copy needs it.
#[derive(Debug)]
pub(super) struct Head {
    pub(super) status: StatusCode,
    pub(super) version: Version,
    pub(super) decoder: Decoder,
    /// Whether the connection can carry the next copy once the body has
    /// been read to its end.
    pub(super) keep_alive: bool,
}

/// One HTTP/1.1 connection and its buffers, kept with the connection so a
/// copy on a kept connection allocates none.
pub(super) struct Conn {
    io: Io,
    /// Bytes read are `buf[start..end]`; the rest of `buf` is room, zeroed
    /// once when it grew.
    buf: Vec<u8>,
    start: usize,
    end: usize,
    /// The request being written.
    out: Vec<u8>,
    /// The largest answer head, and trailer section, it reads.
    max_head: usize,
}

impl Conn {
    /// A connection reading answer heads, and trailer sections, of at
    /// most `max_head` bytes.
    pub(super) fn new(io: Io, max_head: usize) -> Conn {
        Conn {
            io,
            buf: Vec::new(),
            start: 0,
            end: 0,
            out: Vec::new(),
            max_head,
        }
    }

    /// The largest trailer section an answer's body may end with.
    pub(super) fn max_trailers(&self) -> usize {
        self.max_head
    }

    /// Whether a kept connection can carry another copy: nothing has
    /// arrived on it since its last answer ended, neither bytes nor its
    /// close. One poll with a waker that does nothing, so it reads from
    /// the socket only when the runtime has seen it become readable.
    pub(super) fn is_open(&mut self) -> bool {
        if self.start != self.end {
            return false;
        }
        let mut cx = Context::from_waker(Waker::noop());
        let mut probe = [0u8; 1];
        let mut probe = ReadBuf::new(&mut probe);
        Pin::new(&mut self.io)
            .poll_read(&mut cx, &mut probe)
            .is_pending()
    }

    /// The bytes read and not yet consumed.
    pub(super) fn data(&self) -> &[u8] {
        &self.buf[self.start..self.end]
    }

    pub(super) fn consume(&mut self, n: usize) {
        self.start += n;
        debug_assert!(self.start <= self.end);
        if self.start == self.end {
            self.start = 0;
            self.end = 0;
        }
    }

    /// Reads what has arrived into the buffer, moving what is left to its
    /// front or growing it when it is full. `Ok(0)` at the end of the
    /// stream.
    pub(super) fn poll_fill(&mut self, cx: &mut Context<'_>) -> Poll<io::Result<usize>> {
        if self.end == self.buf.len() {
            if self.start > 0 {
                self.buf.copy_within(self.start..self.end, 0);
                self.end -= self.start;
                self.start = 0;
            } else {
                self.buf.resize(self.buf.len() + READ_CHUNK, 0);
            }
        }
        let mut room = ReadBuf::new(&mut self.buf[self.end..]);
        ready!(Pin::new(&mut self.io).poll_read(cx, &mut room))?;
        let n = room.filled().len();
        self.end += n;
        Poll::Ready(Ok(n))
    }

    /// Writes the request, with `parts`' head (in origin form) and
    /// `body` framed as `framing`, then reads the answer's head, skipping
    /// interim answers.
    pub(super) async fn exchange(
        &mut self,
        parts: &Parts,
        framing: Framing,
        body: &mut Body,
    ) -> Result<Head, Failed> {
        self.write(parts, framing, body).await?;
        self.read_head(&parts.method).await
    }

    async fn write(
        &mut self,
        parts: &Parts,
        framing: Framing,
        body: &mut Body,
    ) -> Result<(), Failed> {
        let mut out = std::mem::take(&mut self.out);
        out.clear();
        encode_head(&parts.method, &parts.uri, &parts.headers, framing, &mut out);
        let written = self.write_body(framing, body, &mut out).await;
        self.out = out;
        written
    }

    /// Writes `out`, the head, with the body after it: whatever of the
    /// body is ready goes in the same write, and the rest as it comes.
    async fn write_body(
        &mut self,
        framing: Framing,
        body: &mut Body,
        out: &mut Vec<u8>,
    ) -> Result<(), Failed> {
        let mut sent: u64 = 0;
        let mut trailers = None;
        if framing != Framing::Empty && !body.is_end_stream() {
            loop {
                if out.len() >= WRITE_CHUNK {
                    self.write_out(out).await?;
                }
                // What is ready now joins what is already gathered; only
                // when the body has to wait is the gathered part written.
                let frame =
                    match poll_fn(|cx| Poll::Ready(Pin::new(&mut *body).poll_frame(cx))).await {
                        Poll::Ready(f) => f,
                        Poll::Pending => {
                            if !out.is_empty() {
                                self.write_out(out).await?;
                            }
                            poll_fn(|cx| Pin::new(&mut *body).poll_frame(cx)).await
                        }
                    };
                let frame = match frame {
                    None => break,
                    Some(Err(e)) => return Err(Failed::Body(e)),
                    Some(Ok(frame)) => frame,
                };
                let frame = match frame.into_data() {
                    Ok(data) => {
                        sent += data.len() as u64;
                        match framing {
                            Framing::Length(n) if sent > n => {
                                return Err(Failed::Wire(ClientError::Protocol));
                            }
                            Framing::Chunked { .. } if !data.is_empty() => {
                                encode_chunk(&data, out);
                            }
                            _ => out.extend_from_slice(&data),
                        }
                        continue;
                    }
                    Err(frame) => frame,
                };
                if let Ok(t) = frame.into_trailers() {
                    trailers = Some(t);
                }
            }
        }
        match framing {
            Framing::Length(n) if sent != n => return Err(Failed::Wire(ClientError::Protocol)),
            Framing::Empty if sent != 0 => return Err(Failed::Wire(ClientError::Protocol)),
            Framing::Chunked { .. } => {
                out.extend_from_slice(b"0\r\n");
                for (name, value) in trailers.iter().flatten() {
                    encode_field(name.as_str().as_bytes(), value.as_bytes(), out);
                }
                out.extend_from_slice(b"\r\n");
            }
            _ => {}
        }
        self.write_out(out).await?;
        self.io.flush().await.map_err(|_| Failed::Stale)
    }

    async fn write_out(&mut self, out: &mut Vec<u8>) -> Result<(), Failed> {
        let written = self.io.write_all(out).await;
        out.clear();
        written.map_err(|_| Failed::Stale)
    }

    async fn read_head(&mut self, method: &Method) -> Result<Head, Failed> {
        let max_head = self.max_head;
        let mut got_any = !self.data().is_empty();
        loop {
            if !self.data().is_empty() {
                let mut fields = Fields::default();
                match parse_head(self.data(), |n, v| fields.add(n, v)) {
                    Ok(Some(status)) => {
                        let (code, n) = (status.code, status.len);
                        let head = head_of(method, status, &fields)?;
                        self.consume(n);
                        match head {
                            Some(head) => return Ok(head),
                            // An interim answer (`100 Continue`, `103
                            // Early Hints`): the final one follows.
                            None => {
                                debug_assert!((100..200).contains(&code));
                                continue;
                            }
                        }
                    }
                    Ok(None) => {
                        if self.data().len() >= max_head {
                            return Err(Failed::Wire(ClientError::HeadersTooLarge));
                        }
                    }
                    Err(HeadError::TooMany) => {
                        return Err(Failed::Wire(ClientError::HeadersTooLarge));
                    }
                    Err(HeadError::Invalid) => return Err(Failed::Wire(ClientError::Protocol)),
                }
            }
            match poll_fn(|cx| self.poll_fill(cx)).await {
                Ok(n) if n > 0 => got_any = true,
                _ if got_any => return Err(Failed::Wire(ClientError::Protocol)),
                _ => return Err(Failed::Stale),
            }
        }
    }
}

/// Requests whose bodies are all here, encoded one after another to go
/// out pipelined in one write ([`Conn::pipeline`]), with the method of
/// each kept to read its answer. Kept and cleared between batches, so a
/// batch on a kept connection allocates nothing once it has grown.
#[derive(Debug, Default)]
pub(super) struct Batch {
    out: Vec<u8>,
    methods: Vec<Method>,
}

impl Batch {
    /// Adds a request with `method`, `uri` (in origin form), `headers` and `body`, all of it, framed as
    /// its headers say (chunked, with its `trailers`, when they say
    /// chunked or give no length and there is a body). A CONNECT, or a
    /// request its headers cannot frame or whose body is not the length
    /// they give, is refused and leaves the batch as it was.
    pub(super) fn push(
        &mut self,
        method: &Method,
        uri: &Uri,
        headers: &HeaderMap,
        body: &[u8],
        trailers: Option<&HeaderMap>,
    ) -> Result<(), ClientError> {
        if *method == Method::CONNECT {
            return Err(ClientError::Protocol);
        }
        let framing = Framing::of(headers, body.is_empty() && trailers.is_none())?;
        match framing {
            Framing::Empty if trailers.is_some() => return Err(ClientError::Protocol),
            Framing::Length(n) if n != body.len() as u64 || trailers.is_some() => {
                return Err(ClientError::Protocol);
            }
            _ => {}
        }
        let mark = self.out.len();
        encode_head(method, uri, headers, framing, &mut self.out);
        match framing {
            Framing::Chunked { .. } => {
                if !body.is_empty() {
                    encode_chunk(body, &mut self.out);
                }
                self.out.extend_from_slice(b"0\r\n");
                for (name, value) in trailers.into_iter().flatten() {
                    encode_field(name.as_str().as_bytes(), value.as_bytes(), &mut self.out);
                }
                self.out.extend_from_slice(b"\r\n");
            }
            Framing::Length(_) => self.out.extend_from_slice(body),
            Framing::Empty => {}
        }
        debug_assert!(self.out.len() > mark);
        self.methods.push(method.clone());
        Ok(())
    }

    /// Adds a copy with no body of a request with `method`, `uri` (in
    /// origin form) and `headers`, framed as the copy sent alone is: its
    /// `Content-Length` left out, `content-length: 0` for a POST, PUT or
    /// PATCH, and a chunked one given its last chunk at once. With
    /// `shadow`, the host name of its `Host` gets [`SHADOW_SUFFIX`] as it
    /// is written, with no copy of the headers or the host made. A
    /// CONNECT, or a transfer coding other than chunked last, is refused
    /// and leaves the batch as it was.
    ///
    /// [`SHADOW_SUFFIX`]: crate::mirror::SHADOW_SUFFIX
    pub(super) fn push_empty(
        &mut self,
        method: &Method,
        uri: &Uri,
        headers: &HeaderMap,
        shadow: bool,
    ) -> Result<(), ClientError> {
        if *method == Method::CONNECT {
            return Err(ClientError::Protocol);
        }
        let chunked = headers.contains_key(TRANSFER_ENCODING);
        if chunked && !last_coding_is_chunked(headers) {
            return Err(ClientError::Protocol);
        }
        let out = &mut self.out;
        out.extend_from_slice(method.as_str().as_bytes());
        out.push(b' ');
        let target = uri.path_and_query().map_or("/", |p| p.as_str());
        out.extend_from_slice(if target.is_empty() {
            b"/"
        } else {
            target.as_bytes()
        });
        out.extend_from_slice(b" HTTP/1.1\r\n");
        for (name, value) in headers {
            if *name == CONTENT_LENGTH {
                continue;
            }
            // As the copy sent alone: a host that is not visible ASCII
            // keeps its name.
            if let Some(host) = value.to_str().ok().filter(|h| shadow && !h.is_empty())
                && *name == HOST
            {
                let (host, port) = crate::mirror::split_port(host);
                out.extend_from_slice(b"host: ");
                out.extend_from_slice(host.as_bytes());
                out.extend_from_slice(crate::mirror::SHADOW_SUFFIX.as_bytes());
                out.extend_from_slice(port.as_bytes());
                out.extend_from_slice(b"\r\n");
                continue;
            }
            encode_field(name.as_str().as_bytes(), value.as_bytes(), out);
        }
        if !chunked && matches!(*method, Method::POST | Method::PUT | Method::PATCH) {
            out.extend_from_slice(b"content-length: 0\r\n");
        }
        out.extend_from_slice(b"\r\n");
        if chunked {
            out.extend_from_slice(b"0\r\n\r\n");
        }
        self.methods.push(method.clone());
        Ok(())
    }

    /// The requests in the batch.
    pub(super) fn len(&self) -> usize {
        self.methods.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.methods.is_empty()
    }

    /// Empties the batch, keeping its room.
    pub(super) fn clear(&mut self) {
        self.out.clear();
        self.methods.clear();
    }

    /// The bytes of the batch, as they go on the wire.
    #[cfg(test)]
    pub(super) fn wire(&self) -> &[u8] {
        &self.out
    }
}

/// How a pipelined batch went, past its write ([`Conn::pipeline`]).
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Piped {
    /// The answers read to their end, in the order of the requests: the
    /// first `answered.len()` requests were answered, the rest not.
    pub(super) answered: Vec<StatusCode>,
    /// Why the rest were not, when some were not.
    pub(super) failed: Option<ClientError>,
    /// Whether the connection can carry the next copy: every answer was
    /// read to its end, the last let the connection be kept and nothing
    /// followed it.
    pub(super) keep_alive: bool,
}

impl Conn {
    /// Writes `batch`, every request in it, in one write, and reads their
    /// answers in order, each to the end of its body, which nobody reads.
    /// `batch` is not empty. `Err(Failed::Stale)`, its only error, when
    /// the connection was gone before any of the first answer arrived, so the batch can go again on another;
    /// past that, an answer that is broken or cannot be followed (it
    /// closes the connection, or its body runs to the close) leaves the
    /// requests after it unanswered, as [`Piped`] tells.
    pub(super) async fn pipeline(&mut self, batch: &Batch) -> Result<Piped, Failed> {
        debug_assert!(!batch.is_empty(), "a batch carries a copy");
        let mut answered = Vec::with_capacity(batch.len());
        self.io
            .write_all(&batch.out)
            .await
            .map_err(|_| Failed::Stale)?;
        self.io.flush().await.map_err(|_| Failed::Stale)?;
        let last = batch.len() - 1;
        for (i, method) in batch.methods.iter().enumerate() {
            let head = match self.read_head(method).await {
                Ok(head) => head,
                Err(Failed::Stale) if i == 0 => return Err(Failed::Stale),
                Err(Failed::Wire(e)) => return Ok(Piped::cut(answered, e)),
                Err(_) => return Ok(Piped::cut(answered, ClientError::Protocol)),
            };
            let mut decoder = head.decoder;
            if let Err(e) = self.drain(&mut decoder).await {
                return Ok(Piped::cut(answered, e));
            }
            answered.push(head.status);
            if !head.keep_alive && i < last {
                // The shadow closes after this answer: the requests
                // after it were not answered.
                return Ok(Piped::cut(answered, ClientError::Protocol));
            }
            if i == last {
                return Ok(Piped {
                    answered,
                    failed: None,
                    keep_alive: head.keep_alive && self.data().is_empty(),
                });
            }
        }
        unreachable!("the last answer returns")
    }

    /// Reads a body framed by `decoder` to its end, discarding it. A body
    /// read to the close ends there.
    async fn drain(&mut self, decoder: &mut Decoder) -> Result<(), ClientError> {
        loop {
            let (used, step) = decoder
                .decode(self.data(), self.max_head)
                .map_err(|()| ClientError::Protocol)?;
            self.consume(used);
            match step {
                Step::Data(_) => {}
                Step::Done => return Ok(()),
                Step::More => match poll_fn(|cx| self.poll_fill(cx)).await {
                    Ok(n) if n > 0 => {}
                    Ok(_) if *decoder == Decoder::Close => {
                        *decoder = Decoder::Done;
                        return Ok(());
                    }
                    _ => return Err(ClientError::Protocol),
                },
            }
        }
    }
}

impl Piped {
    /// The requests after `answered` were not answered, for `why`.
    fn cut(answered: Vec<StatusCode>, why: ClientError) -> Piped {
        Piped {
            answered,
            failed: Some(why),
            keep_alive: false,
        }
    }
}

/// The head of a parsed answer to a request with `method`, or `None` for
/// an interim one.
fn head_of(method: &Method, resp: Status, fields: &Fields<'_>) -> Result<Option<Head>, Failed> {
    let protocol = || Failed::Wire(ClientError::Protocol);
    let status = StatusCode::from_u16(resp.code).map_err(|_| protocol())?;
    // A copy never asks to switch protocols, so a 101 is not an answer it
    // can read.
    if status == StatusCode::SWITCHING_PROTOCOLS || *method == Method::CONNECT {
        return Err(protocol());
    }
    if status.is_informational() {
        return Ok(None);
    }
    let version = if resp.minor == 1 {
        Version::HTTP_11
    } else {
        Version::HTTP_10
    };
    let mut keep_alive = if version == Version::HTTP_11 {
        !fields.close
    } else {
        fields.keep_alive
    };
    let decoder = if *method == Method::HEAD
        || status == StatusCode::NO_CONTENT
        || status == StatusCode::NOT_MODIFIED
    {
        Decoder::Length(0)
    } else if let Some(codings) = fields.codings {
        // The last Transfer-Encoding field's last coding decides.
        let chunked = codings
            .rsplit(|&b| b == b',')
            .next()
            .is_some_and(|c| c.trim_ascii().eq_ignore_ascii_case(b"chunked"));
        if chunked && version == Version::HTTP_11 {
            Decoder::Chunked(Chunk::Size)
        } else {
            // Read to the close, which then cannot carry another copy.
            keep_alive = false;
            Decoder::Close
        }
    } else if fields.bad_length {
        return Err(protocol());
    } else {
        match fields.length {
            Some(n) => Decoder::Length(n),
            None => {
                keep_alive = false;
                Decoder::Close
            }
        }
    };
    Ok(Some(Head {
        status,
        version,
        decoder,
        keep_alive,
    }))
}

/// `method target HTTP/1.1`, the header fields, and the framing's when
/// the writer adds it.
fn encode_head(
    method: &Method,
    uri: &Uri,
    headers: &HeaderMap,
    framing: Framing,
    out: &mut Vec<u8>,
) {
    out.extend_from_slice(method.as_str().as_bytes());
    out.push(b' ');
    let target = uri.path_and_query().map_or("/", |p| p.as_str());
    out.extend_from_slice(if target.is_empty() {
        b"/"
    } else {
        target.as_bytes()
    });
    out.extend_from_slice(b" HTTP/1.1\r\n");
    for (name, value) in headers {
        encode_field(name.as_str().as_bytes(), value.as_bytes(), out);
    }
    if framing == (Framing::Chunked { added: true }) {
        out.extend_from_slice(b"transfer-encoding: chunked\r\n");
    }
    out.extend_from_slice(b"\r\n");
}

fn encode_field(name: &[u8], value: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(name);
    out.extend_from_slice(b": ");
    out.extend_from_slice(value);
    out.extend_from_slice(b"\r\n");
}

/// One chunk: its size in hex, the data and the line end.
fn encode_chunk(data: &[u8], out: &mut Vec<u8>) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let n = data.len();
    let digits = (usize::BITS - n.leading_zeros()).div_ceil(4).max(1);
    for i in (0..digits).rev() {
        out.push(HEX[(n >> (i * 4)) & 0xf]);
    }
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(data);
    out.extend_from_slice(b"\r\n");
}

/// Where a chunked body is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Chunk {
    /// At a chunk-size line.
    Size,
    /// In a chunk's data, this much of it left.
    Data(u64),
    /// At the line end after a chunk's data.
    DataEnd,
    /// In the trailer section, this many bytes of it read.
    Trailers(usize),
}

/// How an answer's body is read off the connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Decoder {
    /// This many bytes left.
    Length(u64),
    /// Chunked.
    Chunked(Chunk),
    /// To the close.
    Close,
    /// Read to its end.
    Done,
}

/// What [`Decoder::decode`] found.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// Body bytes.
    Data(Bytes),
    /// The end of the body.
    Done,
    /// It needs more bytes than are buffered.
    More,
}

impl Decoder {
    /// Whether the body has been read to its end.
    pub(super) fn ended(&self) -> bool {
        matches!(self, Decoder::Done | Decoder::Length(0))
    }

    /// Reads the next step of the body from `data`, the bytes buffered,
    /// and how many of them it used. A trailer section is read past and
    /// may be at most `max_trailers` bytes. `Err` when the body is not
    /// well framed.
    pub(super) fn decode(&mut self, data: &[u8], max_trailers: usize) -> Result<(usize, Step), ()> {
        let mut used = 0;
        loop {
            let rest = &data[used..];
            match *self {
                Decoder::Done | Decoder::Length(0) => {
                    *self = Decoder::Done;
                    return Ok((used, Step::Done));
                }
                Decoder::Length(n) => {
                    if rest.is_empty() {
                        return Ok((used, Step::More));
                    }
                    let take = rest.len().min(usize::try_from(n).unwrap_or(usize::MAX));
                    *self = Decoder::Length(n - take as u64);
                    return Ok((
                        used + take,
                        Step::Data(Bytes::copy_from_slice(&rest[..take])),
                    ));
                }
                Decoder::Close => {
                    if rest.is_empty() {
                        return Ok((used, Step::More));
                    }
                    return Ok((data.len(), Step::Data(Bytes::copy_from_slice(rest))));
                }
                Decoder::Chunked(Chunk::Size) => match chunk_size(rest)? {
                    Some((n, 0)) => {
                        used += n;
                        *self = Decoder::Chunked(Chunk::Trailers(0));
                    }
                    Some((n, size)) => {
                        used += n;
                        *self = Decoder::Chunked(Chunk::Data(size));
                    }
                    None => return Ok((used, Step::More)),
                },
                Decoder::Chunked(Chunk::Data(n)) => {
                    if rest.is_empty() {
                        return Ok((used, Step::More));
                    }
                    let take = rest.len().min(usize::try_from(n).unwrap_or(usize::MAX));
                    let left = n - take as u64;
                    *self = Decoder::Chunked(if left == 0 {
                        Chunk::DataEnd
                    } else {
                        Chunk::Data(left)
                    });
                    return Ok((
                        used + take,
                        Step::Data(Bytes::copy_from_slice(&rest[..take])),
                    ));
                }
                Decoder::Chunked(Chunk::DataEnd) => match rest {
                    [b'\r', b'\n', ..] => {
                        used += 2;
                        *self = Decoder::Chunked(Chunk::Size);
                    }
                    [] | [b'\r'] => return Ok((used, Step::More)),
                    _ => return Err(()),
                },
                Decoder::Chunked(Chunk::Trailers(read)) => {
                    let Some(line) = rest.windows(2).position(|w| w == b"\r\n") else {
                        if read + rest.len() > max_trailers {
                            return Err(());
                        }
                        return Ok((used, Step::More));
                    };
                    used += line + 2;
                    if line == 0 {
                        *self = Decoder::Done;
                        return Ok((used, Step::Done));
                    }
                    let read = read + line + 2;
                    if read > max_trailers {
                        return Err(());
                    }
                    *self = Decoder::Chunked(Chunk::Trailers(read));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The whole body `wire` decodes to, fed in pieces at `cuts`, and
    /// whether it ended.
    fn decode_in_pieces(
        mut d: Decoder,
        wire: &[u8],
        cuts: &[usize],
    ) -> Result<(Vec<u8>, bool), ()> {
        let mut buffered = Vec::new();
        let mut body = Vec::new();
        let mut fed = 0;
        let mut ends = cuts.to_vec();
        ends.push(wire.len());
        for end in ends {
            let end = end.clamp(fed, wire.len());
            buffered.extend_from_slice(&wire[fed..end]);
            fed = end;
            loop {
                let (used, step) = d.decode(&buffered, 1024)?;
                buffered.drain(..used);
                match step {
                    Step::Data(b) => body.extend_from_slice(&b),
                    Step::Done => return Ok((body, buffered.is_empty())),
                    Step::More => break,
                }
            }
        }
        Ok((body, false))
    }

    #[test]
    fn bodies_decode_by_their_framing() {
        let chunked = Decoder::Chunked(Chunk::Size);
        /// The body and whether it ended, or a framing error.
        type Decoded = Result<(&'static [u8], bool), ()>;
        let cases: &[(Decoder, &[u8], Decoded)] = &[
            (Decoder::Length(0), b"", Ok((b"", true))),
            (Decoder::Length(5), b"hello", Ok((b"hello", true))),
            (Decoder::Length(5), b"hel", Ok((b"hel", false))),
            (chunked, b"5\r\nhello\r\n0\r\n\r\n", Ok((b"hello", true))),
            (
                chunked,
                b"5;ext=1\r\nhello\r\n1\r\n!\r\n0\r\n\r\n",
                Ok((b"hello!", true)),
            ),
            (
                chunked,
                b"A\r\n0123456789\r\n0\r\nx-t: 1\r\ny: 2\r\n\r\n",
                Ok((b"0123456789", true)),
            ),
            (chunked, b"5\r\nhello\r\n0\r\n", Ok((b"hello", false))),
            (chunked, b"5\r\nhelloXX0\r\n\r\n", Err(())),
            (chunked, b"zz\r\n", Err(())),
            (chunked, b"1\r\na\r\n0\r\nx: 1\r\n\r\n", Ok((b"a", true))),
        ];
        for (d, wire, want) in cases {
            let got = decode_in_pieces(*d, wire, &[]);
            let want = want.map(|(b, ended)| (b.to_vec(), ended));
            assert_eq!(got, want, "{:?}", String::from_utf8_lossy(wire));
        }
    }

    #[test]
    fn trailers_and_chunk_lines_are_bounded() {
        let mut long = b"0\r\nx: ".to_vec();
        long.extend(std::iter::repeat_n(b'a', 2000));
        long.extend_from_slice(b"\r\n\r\n");
        assert_eq!(
            decode_in_pieces(Decoder::Chunked(Chunk::Size), &long, &[]),
            Err(())
        );
        let mut line = b"1;".to_vec();
        line.extend(std::iter::repeat_n(b'e', MAX_CHUNK_LINE + 1));
        assert_eq!(
            decode_in_pieces(Decoder::Chunked(Chunk::Size), &line, &[]),
            Err(())
        );
        // Bytes after the end are left in the buffer, so the connection
        // is not kept.
        assert_eq!(
            decode_in_pieces(Decoder::Length(2), b"okextra", &[]),
            Ok((b"ok".to_vec(), false))
        );
    }

    #[test]
    fn answer_heads_parse_strictly() {
        type Want = Result<Option<(usize, u8, u16, Vec<(&'static str, &'static str)>)>, HeadError>;
        let ok = |len, minor, code, f: &[(&'static str, &'static str)]| -> Want {
            Ok(Some((len, minor, code, f.to_vec())))
        };
        let cases: Vec<(&[u8], Want)> = vec![
            (b"HTTP/1.1 200 OK\r\n\r\nbody", ok(19, 1, 200, &[])),
            (b"HTTP/1.0 404\r\n\r\n", ok(16, 0, 404, &[])),
            (
                b"HTTP/1.1 200 \xe9t\xe9\r\nA-b: x \r\nc:\r\nd:  v\tw\r\n\r\n",
                ok(42, 1, 200, &[("A-b", "x"), ("c", ""), ("d", "v\tw")]),
            ),
            (b"HTTP/1.1 200 OK\r\nx: 1\r\n", Ok(None)),
            (b"", Ok(None)),
            (b"HTT", Ok(None)),
            (b"HTTX", Err(HeadError::Invalid)),
            (b"HTTP/2 200\r\n\r\n", Err(HeadError::Invalid)),
            (b"HTTP/1.2 200\r\n\r\n", Err(HeadError::Invalid)),
            (b"HTTP/1.1 20\r\n\r\n", Err(HeadError::Invalid)),
            (b"HTTP/1.1 2000\r\n\r\n", Err(HeadError::Invalid)),
            (b"HTTP/1.1  200\r\n\r\n", Err(HeadError::Invalid)),
            (
                b"HTTP/1.1 200 OK\r\nno colon\r\n\r\n",
                Err(HeadError::Invalid),
            ),
            (
                b"HTTP/1.1 200 OK\r\nbad name: x\r\n\r\n",
                Err(HeadError::Invalid),
            ),
            (b"HTTP/1.1 200 OK\r\n: x\r\n\r\n", Err(HeadError::Invalid)),
            (
                b"HTTP/1.1 200 OK\r\nx: 1\r\n folded\r\n\r\n",
                Err(HeadError::Invalid),
            ),
            (
                b"HTTP/1.1 200 OK\r\nx: a\nb: c\r\n\r\n",
                Err(HeadError::Invalid),
            ),
            (
                b"HTTP/1.1 200 OK\r\nx: a\rb\r\n\r\n",
                Err(HeadError::Invalid),
            ),
            (
                b"HTTP/1.1 200 OK\r\nx: \x00\r\n\r\n",
                Err(HeadError::Invalid),
            ),
        ];
        for (wire, want) in cases {
            let mut fields = Vec::new();
            let got = parse_head(wire, |n, v| {
                fields.push((
                    String::from_utf8_lossy(n).into_owned(),
                    String::from_utf8_lossy(v).into_owned(),
                ))
            })
            .map(|p| p.map(|p| (p.len, p.minor, p.code, fields)));
            let want = want.map(|w| {
                w.map(|(l, m, c, f)| {
                    let f = f
                        .iter()
                        .map(|(n, v)| (n.to_string(), v.to_string()))
                        .collect::<Vec<_>>();
                    (l, m, c, f)
                })
            });
            assert_eq!(got, want, "{:?}", String::from_utf8_lossy(wire));
        }
        let mut many = b"HTTP/1.1 200 OK\r\n".to_vec();
        for i in 0..=MAX_HEADERS {
            many.extend_from_slice(format!("x-{i}: {i}\r\n").as_bytes());
        }
        many.extend_from_slice(b"\r\n");
        assert_eq!(parse_head(&many, |_, _| {}), Err(HeadError::TooMany));
        // Exactly the most is allowed.
        let mut most = b"HTTP/1.1 200 OK\r\n".to_vec();
        for i in 0..MAX_HEADERS {
            most.extend_from_slice(format!("x-{i}: {i}\r\n").as_bytes());
        }
        most.extend_from_slice(b"\r\n");
        let mut seen = 0;
        let got = parse_head(&most, |_, _| seen += 1);
        assert_eq!(got.map(|s| s.map(|s| s.len)), Ok(Some(most.len())));
        assert_eq!(seen, MAX_HEADERS);
    }

    #[test]
    fn a_broken_line_is_refused_before_the_head_is_complete() {
        // A line that has ended and can never be valid needs no more of
        // the head; a line still arriving is not judged.
        for wire in [
            &b"HTTP/1.1 200 OK\r\nno colon\r\n"[..],
            b"HTTP/1.1 200 OK\r\nx: a\n",
            b"HTTP/1.1 20\r\n",
            b"HTTP/1.1 200 OK\n",
            b"\n",
        ] {
            assert_eq!(
                parse_head(wire, |_, _| {}),
                Err(HeadError::Invalid),
                "{:?}",
                String::from_utf8_lossy(wire)
            );
        }
        for wire in [
            &b"HTTP/1.1 200 OK\r\nno colon"[..],
            b"HTTP/1.1 200 OK\r\nx: a\r",
            b"HTTP/1.1 20",
        ] {
            assert_eq!(parse_head(wire, |_, _| {}), Ok(None));
        }
    }

    /// The head [`head_of`] makes of `wire`'s answer to `method`.
    fn head(method: &Method, wire: &[u8]) -> Result<Option<(u16, Decoder, bool)>, ClientError> {
        let mut fields = Fields::default();
        let status = parse_head(wire, |n, v| fields.add(n, v))
            .expect("a head")
            .expect("all of it");
        match head_of(method, status, &fields) {
            Ok(h) => Ok(h.map(|h| (h.status.as_u16(), h.decoder, h.keep_alive))),
            Err(Failed::Wire(e)) => Err(e),
            Err(e) => panic!("{e:?}"),
        }
    }

    #[test]
    fn answers_are_framed_by_their_fields() {
        let get = Method::GET;
        type Want = Result<Option<(u16, Decoder, bool)>, ClientError>;
        let cases: &[(&Method, &[u8], Want)] = &[
            (
                &get,
                b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\n",
                Ok(Some((200, Decoder::Length(2), true))),
            ),
            (
                &get,
                b"HTTP/1.1 200 OK\r\nContent-Length: 3, 3\r\ncontent-length: 3\r\n\r\n",
                Ok(Some((200, Decoder::Length(3), true))),
            ),
            (
                &get,
                b"HTTP/1.1 200 OK\r\ncontent-length: 3\r\ncontent-length: 4\r\n\r\n",
                Err(ClientError::Protocol),
            ),
            (
                &get,
                b"HTTP/1.1 200 OK\r\ncontent-length: x\r\n\r\n",
                Err(ClientError::Protocol),
            ),
            // A Transfer-Encoding outranks a broken Content-Length, and
            // so do a HEAD and a 204.
            (
                &get,
                b"HTTP/1.1 200 OK\r\ncontent-length: x\r\ntransfer-encoding: chunked\r\n\r\n",
                Ok(Some((200, Decoder::Chunked(Chunk::Size), true))),
            ),
            (
                &Method::HEAD,
                b"HTTP/1.1 200 OK\r\ncontent-length: x\r\n\r\n",
                Ok(Some((200, Decoder::Length(0), true))),
            ),
            (
                &get,
                b"HTTP/1.1 204 No Content\r\ncontent-length: x\r\n\r\n",
                Ok(Some((204, Decoder::Length(0), true))),
            ),
            // The last Transfer-Encoding field's last coding decides.
            (
                &get,
                b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\nTransfer-Encoding: gzip\r\n\r\n",
                Ok(Some((200, Decoder::Close, false))),
            ),
            (
                &get,
                b"HTTP/1.1 200 OK\r\ntransfer-encoding: gzip, Chunked\r\n\r\n",
                Ok(Some((200, Decoder::Chunked(Chunk::Size), true))),
            ),
            (
                &get,
                b"HTTP/1.0 200 OK\r\ntransfer-encoding: chunked\r\nconnection: keep-alive\r\n\r\n",
                Ok(Some((200, Decoder::Close, false))),
            ),
            (
                &get,
                b"HTTP/1.1 200 OK\r\n\r\n",
                Ok(Some((200, Decoder::Close, false))),
            ),
            // Connection's tokens, in any field and any case.
            (
                &get,
                b"HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: upgrade, Close\r\n\r\n",
                Ok(Some((200, Decoder::Length(0), false))),
            ),
            (
                &get,
                b"HTTP/1.0 200 OK\r\ncontent-length: 0\r\nconnection: x\r\nConnection: Keep-Alive\r\n\r\n",
                Ok(Some((200, Decoder::Length(0), true))),
            ),
            (
                &get,
                b"HTTP/1.0 200 OK\r\ncontent-length: 0\r\n\r\n",
                Ok(Some((200, Decoder::Length(0), false))),
            ),
            (&get, b"HTTP/1.1 103 Early Hints\r\nlink: </a>\r\n\r\n", Ok(None)),
            (
                &get,
                b"HTTP/1.1 101 Switching Protocols\r\n\r\n",
                Err(ClientError::Protocol),
            ),
            (&get, b"HTTP/1.1 099 x\r\n\r\n", Err(ClientError::Protocol)),
        ];
        for (method, wire, want) in cases {
            assert_eq!(
                head(method, wire),
                *want,
                "{:?}",
                String::from_utf8_lossy(wire)
            );
        }
    }

    #[test]
    fn chunk_size_lines_parse_strictly() {
        type Line = Result<Option<(usize, u64)>, ()>;
        let cases: &[(&[u8], Line)] = &[
            (b"0\r\n", Ok(Some((3, 0)))),
            (b"1a\r\nxx", Ok(Some((4, 26)))),
            (b"FFFFFFFFFFFFFFFF\r\n", Ok(Some((18, u64::MAX)))),
            (b"5 ;name=value;x\r\n", Ok(Some((17, 5)))),
            (b"5;x", Ok(None)),
            (b"5", Ok(None)),
            (b"5\r", Ok(None)),
            (b"", Ok(None)),
            (b"10000000000000000\r\n", Err(())),
            (b"\r\n", Err(())),
            (b";x\r\n", Err(())),
            (b"g\r\n", Err(())),
            (b"5x", Err(())),
            (b"-5\r\n", Err(())),
            (b"5;a\nb\r\n", Err(())),
        ];
        for (wire, want) in cases {
            assert_eq!(
                chunk_size(wire),
                *want,
                "{:?}",
                String::from_utf8_lossy(wire)
            );
        }
    }

    #[test]
    fn chunks_are_encoded_in_lower_case_hex() {
        for (n, want) in [
            (1usize, "1"),
            (15, "f"),
            (16, "10"),
            (1024, "400"),
            (65_535, "ffff"),
        ] {
            let mut out = Vec::new();
            encode_chunk(&vec![b'x'; n], &mut out);
            let line = out.split(|&b| b == b'\r').next().unwrap();
            assert_eq!(line, want.as_bytes(), "{n}");
            assert_eq!(out.len(), want.len() + 2 + n + 2);
        }
    }

    #[test]
    fn a_batch_encodes_its_requests_back_to_back_and_refuses_what_it_cannot_frame() {
        let h = |pairs: &[(&str, &str)]| {
            let mut m = HeaderMap::new();
            for (k, v) in pairs {
                m.append(
                    http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                    HeaderValue::from_str(v).unwrap(),
                );
            }
            m
        };
        let uri: Uri = "http://ignored/p?q=1".parse().unwrap();
        let mut trailers = HeaderMap::new();
        trailers.insert("x-sum", HeaderValue::from_static("7"));
        let mut b = Batch::default();
        assert!(b.is_empty());
        b.push(&Method::GET, &uri, &h(&[("host", "s")]), b"", None)
            .unwrap();
        b.push(
            &Method::POST,
            &"/up".parse().unwrap(),
            &h(&[("host", "s"), ("content-length", "3")]),
            b"abc",
            None,
        )
        .unwrap();
        b.push(
            &Method::PUT,
            &"/c".parse().unwrap(),
            &h(&[]),
            b"hello",
            None,
        )
        .unwrap();
        b.push(
            &Method::POST,
            &"/t".parse().unwrap(),
            &h(&[("transfer-encoding", "chunked")]),
            b"",
            Some(&trailers),
        )
        .unwrap();
        // No path: the target is `/`.
        b.push(
            &Method::HEAD,
            &Uri::from_static("http://ignored"),
            &h(&[]),
            b"",
            None,
        )
        .unwrap();
        let want: &[u8] = b"GET /p?q=1 HTTP/1.1\r\nhost: s\r\n\r\n\
            POST /up HTTP/1.1\r\nhost: s\r\ncontent-length: 3\r\n\r\nabc\
            PUT /c HTTP/1.1\r\ntransfer-encoding: chunked\r\n\r\n5\r\nhello\r\n0\r\n\r\n\
            POST /t HTTP/1.1\r\ntransfer-encoding: chunked\r\n\r\n0\r\nx-sum: 7\r\n\r\n\
            HEAD / HTTP/1.1\r\n\r\n";
        assert_eq!(
            String::from_utf8_lossy(b.wire()),
            String::from_utf8_lossy(want)
        );
        assert_eq!(b.len(), 5);
        // Refused, and the batch is as it was.
        let before = b.wire().to_vec();
        let refused = [
            b.push(&Method::CONNECT, &uri, &h(&[]), b"", None),
            b.push(
                &Method::POST,
                &uri,
                &h(&[("content-length", "4")]),
                b"abc",
                None,
            ),
            b.push(
                &Method::POST,
                &uri,
                &h(&[("content-length", "3")]),
                b"abc",
                Some(&trailers),
            ),
            b.push(
                &Method::POST,
                &uri,
                &h(&[("transfer-encoding", "gzip")]),
                b"abc",
                None,
            ),
            b.push(
                &Method::POST,
                &uri,
                &h(&[("content-length", "3"), ("content-length", "4")]),
                b"abc",
                None,
            ),
        ];
        for r in refused {
            assert_eq!(r, Err(ClientError::Protocol));
        }
        assert_eq!(b.wire(), &before[..]);
        assert_eq!(b.len(), 5);
        b.clear();
        assert!(b.is_empty() && b.wire().is_empty());
    }

    #[test]
    fn a_copy_with_no_body_is_encoded_from_the_primary_head_as_the_lone_copy_is_framed() {
        let h = |pairs: &[(&str, &str)]| {
            let mut m = HeaderMap::new();
            for (k, v) in pairs {
                m.append(
                    http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                    HeaderValue::from_str(v).unwrap(),
                );
            }
            m
        };
        let mut b = Batch::default();
        // The host gets the suffix before its port, a GET's zero length
        // is left out and every other field goes as it came.
        b.push_empty(
            &Method::GET,
            &"/a?x=1".parse().unwrap(),
            &h(&[
                ("host", "app.example.com:8080"),
                ("content-length", "0"),
                ("x-request-id", "r1"),
            ]),
            true,
        )
        .unwrap();
        // A POST, PUT or PATCH keeps a zero length; an IPv6 host takes
        // the suffix after its bracket.
        b.push_empty(
            &Method::POST,
            &"/b".parse().unwrap(),
            &h(&[("host", "[::1]:80")]),
            true,
        )
        .unwrap();
        // Without the suffix the host goes as it is; a chunked request
        // gets its last chunk at once, and no length.
        b.push_empty(
            &Method::PUT,
            &"/c".parse().unwrap(),
            &h(&[
                ("host", "h"),
                ("transfer-encoding", "chunked"),
                ("content-length", "0"),
            ]),
            false,
        )
        .unwrap();
        // An empty path is written `/`, and an empty host left alone.
        b.push_empty(&Method::DELETE, &Uri::default(), &h(&[("host", "")]), true)
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(b.wire()),
            "GET /a?x=1 HTTP/1.1\r\nhost: app.example.com-shadow:8080\r\nx-request-id: r1\r\n\r\n\
             POST /b HTTP/1.1\r\nhost: [::1]-shadow:80\r\ncontent-length: 0\r\n\r\n\
             PUT /c HTTP/1.1\r\nhost: h\r\ntransfer-encoding: chunked\r\n\r\n0\r\n\r\n\
             DELETE / HTTP/1.1\r\nhost: \r\n\r\n"
        );
        assert_eq!(
            b.methods,
            [Method::GET, Method::POST, Method::PUT, Method::DELETE]
        );

        // What the copy sent alone cannot frame is refused, and leaves the
        // batch as it was.
        let before = b.wire().to_vec();
        let uri: Uri = "/".parse().unwrap();
        assert_eq!(
            b.push_empty(&Method::CONNECT, &uri, &h(&[("host", "h:443")]), true),
            Err(ClientError::Protocol)
        );
        assert_eq!(
            b.push_empty(
                &Method::POST,
                &uri,
                &h(&[("transfer-encoding", "gzip")]),
                true
            ),
            Err(ClientError::Protocol)
        );
        assert_eq!(b.wire(), &before[..]);
        assert_eq!(b.len(), 4);
    }

    #[test]
    fn requests_are_framed_by_their_headers() {
        let h = |pairs: &[(&str, &str)]| {
            let mut m = HeaderMap::new();
            for (k, v) in pairs {
                m.append(
                    http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                    HeaderValue::from_str(v).unwrap(),
                );
            }
            m
        };
        type Fields = &'static [(&'static str, &'static str)];
        let cases: &[(Fields, bool, Result<Framing, ClientError>)] = &[
            (&[], true, Ok(Framing::Empty)),
            (&[], false, Ok(Framing::Chunked { added: true })),
            (&[("content-length", "12")], false, Ok(Framing::Length(12))),
            (&[("content-length", "0")], true, Ok(Framing::Length(0))),
            (&[("content-length", "3, 3")], false, Ok(Framing::Length(3))),
            (
                &[("content-length", "3"), ("content-length", "4")],
                false,
                Err(ClientError::Protocol),
            ),
            (
                &[("content-length", "-1")],
                false,
                Err(ClientError::Protocol),
            ),
            (
                &[("transfer-encoding", "gzip, chunked")],
                false,
                Ok(Framing::Chunked { added: false }),
            ),
            (
                &[("transfer-encoding", "chunked, gzip")],
                false,
                Err(ClientError::Protocol),
            ),
        ];
        for (headers, ended, want) in cases {
            assert_eq!(Framing::of(&h(headers), *ended), *want, "{headers:?}");
        }
    }

    proptest! {
        #[test]
        fn a_chunked_body_decodes_the_same_however_it_arrives(
            chunks in prop::collection::vec(prop::collection::vec(any::<u8>(), 1..300), 0..8),
            cuts in prop::collection::vec(0usize..3000, 0..12),
        ) {
            let mut wire = Vec::new();
            let mut want = Vec::new();
            for c in &chunks {
                encode_chunk(c, &mut wire);
                want.extend_from_slice(c);
            }
            wire.extend_from_slice(b"0\r\nx-sum: 1\r\n\r\n");
            let mut cuts = cuts;
            cuts.sort_unstable();
            let got = decode_in_pieces(Decoder::Chunked(Chunk::Size), &wire, &cuts);
            prop_assert_eq!(got, Ok((want, true)));
        }

        #[test]
        fn a_sized_body_decodes_the_same_however_it_arrives(
            body in prop::collection::vec(any::<u8>(), 0..2000),
            cuts in prop::collection::vec(0usize..2000, 0..12),
        ) {
            let mut cuts = cuts;
            cuts.sort_unstable();
            let got = decode_in_pieces(Decoder::Length(body.len() as u64), &body, &cuts);
            prop_assert_eq!(got, Ok((body, true)));
        }
    }
}
