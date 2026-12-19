//! The Redis serialization protocol, RESP2 and RESP3, for the decision
//! service's Redis front end: clients that limit through Redis (an `INCR`
//! window, redis-cell's `CL.THROTTLE`) point at edgefront unchanged.
//!
//! This module is the wire layer. The commands themselves are answered by
//! a [`CommandHandler`]; [`serve`] runs one connection: it reads commands,
//! hands each to the handler, and writes the answers back in order.
//!
//! # Requests
//!
//! [`Decoder`] reads commands as a Redis server does:
//!
//! - a multibulk request, `*<n>\r\n` then `n` bulk strings
//!   `$<len>\r\n<bytes>\r\n`, which is what every client library and
//!   `redis-benchmark` send;
//! - an inline request, one line of arguments split on whitespace with
//!   Redis's quoting (`"..."` with `\n`, `\r`, `\t`, `\b`, `\a`, `\\`,
//!   `\"` and `\xHH`, `'...'` with `\'`), ended by `\n` or `\r\n`, which
//!   is what `telnet`, `nc` and health checks send.
//!
//! An empty request (`*0`, `*-1`, a blank line) is a [`Command`] with no
//! arguments, which [`serve`] skips as Redis does.
//!
//! Commands are decoded in place: a [`Command`] borrows its arguments from
//! the bytes read (or, for an inline command with escapes, from one
//! scratch buffer the decoder reuses), so decoding allocates nothing once
//! the decoder's buffers have grown to the largest command seen. A command
//! that has only partly arrived is not scanned again from its start when
//! more bytes come: the decoder keeps how far it got.
//!
//! # Bounded buffers
//!
//! Nothing a client sends makes the server allocate more than [`Limits`]
//! allows, whatever lengths it declares:
//!
//! | limit | default | over it |
//! |---|---|---|
//! | [`Limits::max_args`] | 1,024 | `ERR Protocol error: invalid multibulk length` |
//! | [`Limits::max_bulk`] | 64 KiB | `ERR Protocol error: invalid bulk length` |
//! | [`Limits::max_inline`] | 64 KiB | `ERR Protocol error: too big inline request` |
//! | [`Limits::max_query`] | 1 MiB | `ERR Protocol error: query buffer limit exceeded` |
//! | [`Limits::flush_bytes`] | 64 KiB | answers written before the rest of the batch |
//!
//! A count is never trusted for a reservation: the argument list grows as
//! arguments arrive. As with Redis, a protocol error is answered with its
//! message and the connection is then closed, since the stream can no
//! longer be framed. An unknown or malformed command is not a protocol
//! error: the handler answers it and the connection carries on.
//!
//! # Pipelining
//!
//! A client may send many commands without waiting. [`serve`] decodes
//! every complete command in what it has read, answers each into one
//! output buffer, and writes that buffer once for the batch, or sooner
//! when it reaches [`Limits::flush_bytes`]. So a pipeline of a hundred
//! commands costs one read and one write, not a hundred of each, and a
//! client that never reads its answers is held back by the socket rather
//! than by memory.
//!
//! # Answers
//!
//! [`Encoder`] writes answers in the protocol the connection has
//! negotiated. A RESP3 type that RESP2 lacks is written as Redis writes it
//! there: a map as a flat array of keys and values, a set or push as an
//! array, a boolean as `1` or `0`, a double, big number or verbatim string
//! as a bulk string, and null as the null bulk string `$-1`.
//!
//! [`Value`] is a decoded answer, for clients of this protocol and tests:
//! [`Value::decode`] reads every RESP2 and RESP3 type, attributes skipped,
//! under the same limits and at most [`MAX_DEPTH`] levels deep.
//!
//! # HELLO and AUTH
//!
//! A connection starts in RESP2. [`serve`] answers `HELLO`, `AUTH` and
//! `QUIT` itself, since they change the connection rather than ask for a
//! decision:
//!
//! - `HELLO [protover [AUTH username password] [SETNAME clientname]]`
//!   switches to RESP2 or RESP3 (anything else is `NOPROTO`) and answers
//!   the server's description as a map, in the new protocol: `server`
//!   (`edgefront`), `version` (the Redis version whose commands it
//!   answers like, `7.2.0`, since clients gate features on it), `proto`,
//!   `id`, `mode` (`standalone`), `role` (`master`) and `modules`
//!   (empty). With `AUTH` it authenticates first and changes nothing if
//!   that fails; with `SETNAME` it names the connection.
//! - `AUTH [username] password` checks [`Credentials`]. With none
//!   configured, as with a Redis that has no password, every connection
//!   is authenticated and `AUTH password` is answered with Redis's error
//!   for that case.
//! - Until a connection has authenticated, every other command is
//!   answered `NOAUTH Authentication required.`
//! - `QUIT` is answered `OK` and the connection closed.
//!
//! # Transactions
//!
//! [`serve`] also answers `MULTI`, `EXEC` and `DISCARD`, since client
//! libraries wrap `INCR` and `EXPIRE` in them (redis-py's default
//! pipeline, go-redis's `TxPipelined`):
//!
//! - after `MULTI`, each command is checked with
//!   [`CommandHandler::check`] and answered `QUEUED`, or with the check's
//!   error, which marks the transaction failed;
//! - `EXEC` answers an array holding each queued command's answer in
//!   order, or `EXECABORT` when one failed its check, and `DISCARD` drops
//!   the queue;
//! - `HELLO`, `AUTH`, `MULTI` and `WATCH` inside a transaction are
//!   refused as Redis refuses them, and a queue over [`Limits::max_query`]
//!   bytes fails the transaction rather than growing.
//!
//! The queued commands run one after another with nothing in between
//! from this connection. Each is atomic on its own, as every command the
//! handler answers is, but another connection's commands may run between
//! two of them: `INCR` then `EXPIRE` in one transaction still counts and
//! expires a window correctly, while a `WATCH`-based compare and set is
//! not offered.

use std::fmt;
use std::io;
use std::ops::Range;
use std::sync::Arc;

use bytes::{Buf, BufMut, BytesMut};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// How deep [`Value::decode`] reads nested aggregates.
pub const MAX_DEPTH: usize = 32;

/// The Redis version `HELLO` reports, whose commands the server answers
/// like.
pub const REDIS_VERSION: &str = "7.2.0";

/// The longest `*<n>` or `$<len>` line a client may send, CRLF included.
/// A valid count has at most 20 digits and a sign, and Redis refuses
/// leading zeros, so a longer line is never a valid header.
const MAX_HEADER: usize = 32;

/// The protocol a connection speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Protocol {
    /// RESP2, what a connection starts in.
    #[default]
    Resp2,
    /// RESP3, after `HELLO 3`.
    Resp3,
}

impl Protocol {
    /// The protocol version, 2 or 3.
    pub fn version(self) -> i64 {
        match self {
            Protocol::Resp2 => 2,
            Protocol::Resp3 => 3,
        }
    }
}

/// What a connection may make the server hold. See the [module
/// documentation](self#bounded-buffers).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    /// The most arguments in one command.
    pub max_args: usize,
    /// The longest argument, in bytes.
    pub max_bulk: usize,
    /// The longest inline command line, in bytes.
    pub max_inline: usize,
    /// The most bytes read and not yet decoded into a whole command.
    pub max_query: usize,
    /// The most answer bytes held before they are written.
    pub flush_bytes: usize,
    /// The most bytes asked of the socket in one read.
    pub read_chunk: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_args: 1024,
            max_bulk: 64 * 1024,
            max_inline: 64 * 1024,
            max_query: 1024 * 1024,
            flush_bytes: 64 * 1024,
            read_chunk: 16 * 1024,
        }
    }
}

/// A request or answer that cannot be framed. Its [`Display`](fmt::Display)
/// is the message Redis sends for it, after `ERR `.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    /// A `*<n>` count that is not a number or is over [`Limits::max_args`].
    InvalidMultibulkLength,
    /// A `$<len>` length that is not a number, is negative in a request,
    /// or is over [`Limits::max_bulk`].
    InvalidBulkLength,
    /// A `*<n>` line with no CRLF where one must be.
    TooBigMultibulkCount,
    /// A `$<len>` line with no CRLF where one must be.
    TooBigBulkCount,
    /// An argument of a multibulk request that is not a bulk string.
    ExpectedDollar(u8),
    /// An inline line over [`Limits::max_inline`] with no newline.
    TooBigInline,
    /// An inline line whose quotes do not close.
    UnbalancedQuotes,
    /// A bulk string not followed by CRLF.
    ExpectedCrlf,
    /// A partial command over [`Limits::max_query`].
    QueryBufferLimit,
    /// An answer of a type this protocol does not have.
    UnknownType(u8),
    /// An answer's integer, double or boolean that does not parse.
    InvalidValue,
    /// An answer nested more than [`MAX_DEPTH`] deep.
    TooDeep,
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Protocol error: ")?;
        match self {
            ProtocolError::InvalidMultibulkLength => f.write_str("invalid multibulk length"),
            ProtocolError::InvalidBulkLength => f.write_str("invalid bulk length"),
            ProtocolError::TooBigMultibulkCount => f.write_str("too big mbulk count string"),
            ProtocolError::TooBigBulkCount => f.write_str("too big bulk count string"),
            ProtocolError::ExpectedDollar(b) => {
                write!(f, "expected '$', got '{}'", char::from(*b).escape_default())
            }
            ProtocolError::TooBigInline => f.write_str("too big inline request"),
            ProtocolError::UnbalancedQuotes => f.write_str("unbalanced quotes in request"),
            ProtocolError::ExpectedCrlf => f.write_str("expected CRLF after bulk string"),
            ProtocolError::QueryBufferLimit => f.write_str("query buffer limit exceeded"),
            ProtocolError::UnknownType(b) => {
                write!(f, "unknown type '{}'", char::from(*b).escape_default())
            }
            ProtocolError::InvalidValue => f.write_str("invalid value"),
            ProtocolError::TooDeep => f.write_str("nested too deep"),
        }
    }
}

impl std::error::Error for ProtocolError {}

/// One decoded command: its arguments, the first being its name.
#[derive(Debug, Clone, Copy)]
pub struct Command<'a> {
    data: &'a [u8],
    ranges: &'a [Range<usize>],
}

impl<'a> Command<'a> {
    /// How many arguments, the name included.
    pub fn len(&self) -> usize {
        self.ranges.len()
    }

    /// Whether this is an empty request, to be skipped.
    pub fn is_empty(&self) -> bool {
        self.ranges.is_empty()
    }

    /// Argument `i`, 0 being the name.
    pub fn arg(&self, i: usize) -> Option<&'a [u8]> {
        self.ranges.get(i).map(|r| &self.data[r.clone()])
    }

    /// The arguments in order, the name first.
    pub fn args(&self) -> impl ExactSizeIterator<Item = &'a [u8]> + 'a {
        let data = self.data;
        self.ranges.iter().map(move |r| &data[r.clone()])
    }

    /// The command's name, empty for an empty request.
    pub fn name(&self) -> &'a [u8] {
        self.arg(0).unwrap_or_default()
    }

    /// Whether the name is `name`, ignoring ASCII case, as Redis matches
    /// command names.
    pub fn is(&self, name: &str) -> bool {
        self.name().eq_ignore_ascii_case(name.as_bytes())
    }
}

#[derive(Debug, Clone, Copy)]
enum State {
    /// Between commands.
    Start,
    /// In a multibulk request: `remaining` arguments still to come, the
    /// next starting at `pos`.
    Multibulk { remaining: usize, pos: usize },
    /// In an inline line, searched for a newline up to `searched`.
    Inline { searched: usize },
}

/// Decodes the commands a client sends. See the [module
/// documentation](self#requests).
#[derive(Debug)]
pub struct Decoder {
    limits: Limits,
    state: State,
    ranges: Vec<Range<usize>>,
    scratch: Vec<u8>,
}

impl Decoder {
    /// A decoder between commands, under `limits`.
    pub fn new(limits: Limits) -> Decoder {
        Decoder {
            limits,
            state: State::Start,
            ranges: Vec::new(),
            scratch: Vec::new(),
        }
    }

    /// The limits this decoder holds commands to.
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// Decodes the command at the start of `input`, returning it with how
    /// many bytes it took, or `None` when it has not all arrived.
    ///
    /// After `None`, call again with the same bytes and whatever has
    /// arrived since appended: the decoder carries on from where it
    /// stopped. After a command, the next call's input starts after the
    /// bytes it took. After an error, the stream cannot be framed and the
    /// decoder must not be used again.
    pub fn next<'a>(
        &'a mut self,
        input: &'a [u8],
    ) -> Result<Option<(Command<'a>, usize)>, ProtocolError> {
        if let State::Start = self.state {
            let Some(&first) = input.first() else {
                return Ok(None);
            };
            self.ranges.clear();
            if first == b'*' {
                let Some(cr) =
                    find_crlf(input, 0, MAX_HEADER, ProtocolError::TooBigMultibulkCount)?
                else {
                    return Ok(None);
                };
                let n = parse_int(&input[1..cr]).ok_or(ProtocolError::InvalidMultibulkLength)?;
                if n > self.limits.max_args as i64 {
                    return Err(ProtocolError::InvalidMultibulkLength);
                }
                if n <= 0 {
                    return Ok(Some((self.command(input, false), cr + 2)));
                }
                self.state = State::Multibulk {
                    remaining: n as usize,
                    pos: cr + 2,
                };
            } else {
                self.state = State::Inline { searched: 0 };
            }
        }
        match self.state {
            State::Start => unreachable!("set above"),
            State::Multibulk {
                mut remaining,
                mut pos,
            } => {
                while remaining > 0 {
                    let Some(&tag) = input.get(pos) else {
                        self.state = State::Multibulk { remaining, pos };
                        return Ok(None);
                    };
                    if tag != b'$' {
                        return Err(ProtocolError::ExpectedDollar(tag));
                    }
                    let Some(cr) =
                        find_crlf(input, pos, MAX_HEADER, ProtocolError::TooBigBulkCount)?
                    else {
                        self.state = State::Multibulk { remaining, pos };
                        return Ok(None);
                    };
                    let len = parse_int(&input[pos + 1..cr])
                        .filter(|&n| n >= 0 && n <= self.limits.max_bulk as i64)
                        .ok_or(ProtocolError::InvalidBulkLength)?
                        as usize;
                    let start = cr + 2;
                    let end = start + len;
                    if input.len() < end + 2 {
                        self.state = State::Multibulk { remaining, pos };
                        return Ok(None);
                    }
                    if &input[end..end + 2] != b"\r\n" {
                        return Err(ProtocolError::ExpectedCrlf);
                    }
                    self.ranges.push(start..end);
                    pos = end + 2;
                    remaining -= 1;
                }
                self.state = State::Start;
                Ok(Some((self.command(input, false), pos)))
            }
            State::Inline { searched } => {
                let window = input.len().min(self.limits.max_inline + 1);
                let Some(nl) = input[searched..window].iter().position(|&b| b == b'\n') else {
                    if input.len() > self.limits.max_inline {
                        return Err(ProtocolError::TooBigInline);
                    }
                    self.state = State::Inline {
                        searched: input.len(),
                    };
                    return Ok(None);
                };
                let nl = searched + nl;
                let line = match &input[..nl] {
                    [line @ .., b'\r'] => line,
                    line => line,
                };
                split_inline(line, &mut self.scratch, &mut self.ranges)?;
                self.state = State::Start;
                Ok(Some((self.command(input, true), nl + 1)))
            }
        }
    }

    fn command<'a>(&'a self, input: &'a [u8], inline: bool) -> Command<'a> {
        Command {
            data: if inline { &self.scratch } else { input },
            ranges: &self.ranges,
        }
    }
}

/// Finds the CRLF ending the line that starts at `from`, returning the
/// index of its `\r`, `None` when it has not arrived, and `too_big` when
/// there is none within `max` bytes.
fn find_crlf(
    input: &[u8],
    from: usize,
    max: usize,
    too_big: ProtocolError,
) -> Result<Option<usize>, ProtocolError> {
    let window = &input[from..input.len().min(from + max)];
    match window.iter().position(|&b| b == b'\r') {
        Some(i) => match window.get(i + 1).or_else(|| input.get(from + i + 1)) {
            Some(b'\n') => Ok(Some(from + i)),
            Some(_) => Err(ProtocolError::ExpectedCrlf),
            None => Ok(None),
        },
        None if window.len() == max => Err(too_big),
        None => Ok(None),
    }
}

/// Parses a decimal integer as Redis's `string2ll` does: an optional `-`,
/// then digits with no leading zero (unless the number is `0`), nothing
/// else, no overflow.
pub(crate) fn parse_int(s: &[u8]) -> Option<i64> {
    let (neg, digits) = match s {
        [b'-', rest @ ..] => (true, rest),
        _ => (false, s),
    };
    match digits {
        [] => return None,
        [b'0'] => return (!neg).then_some(0),
        [b'0', ..] => return None,
        _ => {}
    }
    let mut n: i64 = 0;
    for &d in digits {
        if !d.is_ascii_digit() {
            return None;
        }
        let d = i64::from(d - b'0');
        n = if neg {
            n.checked_mul(10)?.checked_sub(d)?
        } else {
            n.checked_mul(10)?.checked_add(d)?
        };
    }
    Some(n)
}

/// Splits an inline line into arguments as Redis's `sdssplitargs` does,
/// writing them into `scratch` and their places into `ranges`.
fn split_inline(
    line: &[u8],
    scratch: &mut Vec<u8>,
    ranges: &mut Vec<Range<usize>>,
) -> Result<(), ProtocolError> {
    scratch.clear();
    ranges.clear();
    let space = |b: u8| matches!(b, b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c);
    let ends_token = |i: usize| line.get(i).is_none_or(|&b| space(b));
    let mut i = 0;
    loop {
        while line.get(i).is_some_and(|&b| space(b)) {
            i += 1;
        }
        if i == line.len() {
            return Ok(());
        }
        let start = scratch.len();
        let (mut double, mut single) = (false, false);
        loop {
            let c = line.get(i).copied();
            if double {
                let c = c.ok_or(ProtocolError::UnbalancedQuotes)?;
                match (c, line.get(i + 1).copied()) {
                    (b'\\', Some(b'x'))
                        if line.len() > i + 3
                            && line[i + 2].is_ascii_hexdigit()
                            && line[i + 3].is_ascii_hexdigit() =>
                    {
                        scratch.push((hex(line[i + 2]) << 4) | hex(line[i + 3]));
                        i += 4;
                    }
                    (b'\\', Some(e)) => {
                        scratch.push(match e {
                            b'n' => b'\n',
                            b'r' => b'\r',
                            b't' => b'\t',
                            b'b' => 0x08,
                            b'a' => 0x07,
                            other => other,
                        });
                        i += 2;
                    }
                    (b'"', _) => {
                        if !ends_token(i + 1) {
                            return Err(ProtocolError::UnbalancedQuotes);
                        }
                        i += 1;
                        break;
                    }
                    (c, _) => {
                        scratch.push(c);
                        i += 1;
                    }
                }
            } else if single {
                let c = c.ok_or(ProtocolError::UnbalancedQuotes)?;
                match (c, line.get(i + 1).copied()) {
                    (b'\\', Some(b'\'')) => {
                        scratch.push(b'\'');
                        i += 2;
                    }
                    (b'\'', _) => {
                        if !ends_token(i + 1) {
                            return Err(ProtocolError::UnbalancedQuotes);
                        }
                        i += 1;
                        break;
                    }
                    (c, _) => {
                        scratch.push(c);
                        i += 1;
                    }
                }
            } else {
                match c {
                    None => break,
                    Some(c) if space(c) => break,
                    Some(b'"') => double = true,
                    Some(b'\'') => single = true,
                    Some(c) => scratch.push(c),
                }
                i += 1;
            }
        }
        ranges.push(start..scratch.len());
    }
}

fn hex(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        _ => b - b'A' + 10,
    }
}

/// Writes answers into a buffer in a connection's protocol. See the
/// [module documentation](self#answers).
#[derive(Debug)]
pub struct Encoder<'a> {
    buf: &'a mut BytesMut,
    protocol: Protocol,
}

impl<'a> Encoder<'a> {
    /// An encoder appending to `buf` in `protocol`.
    pub fn new(buf: &'a mut BytesMut, protocol: Protocol) -> Encoder<'a> {
        Encoder { buf, protocol }
    }

    /// The protocol answers are written in.
    pub fn protocol(&self) -> Protocol {
        self.protocol
    }

    /// A simple string, `+OK`. A CR or LF in it is written as a space, as
    /// the line could not be framed otherwise.
    pub fn simple(&mut self, s: &str) {
        self.line(b'+', s.as_bytes());
    }

    /// An error, `-ERR message`: `message` starts with its code. A CR or
    /// LF in it is written as a space.
    pub fn error(&mut self, message: &str) {
        self.line(b'-', message.as_bytes());
    }

    /// An integer.
    pub fn integer(&mut self, n: i64) {
        self.buf.put_u8(b':');
        put_i64(self.buf, n);
        self.buf.put_slice(b"\r\n");
    }

    /// A bulk string.
    pub fn bulk(&mut self, b: &[u8]) {
        self.blob(b'$', b);
    }

    /// Null: `_` in RESP3, the null bulk string in RESP2.
    pub fn null(&mut self) {
        match self.protocol {
            Protocol::Resp3 => self.buf.put_slice(b"_\r\n"),
            Protocol::Resp2 => self.buf.put_slice(b"$-1\r\n"),
        }
    }

    /// The header of an array of `n` values, which follow.
    pub fn array(&mut self, n: usize) {
        self.header(b'*', n);
    }

    /// The header of a map of `n` pairs, whose keys and values follow in
    /// turn: in RESP2 an array of `2n`.
    pub fn map(&mut self, n: usize) {
        match self.protocol {
            Protocol::Resp3 => self.header(b'%', n),
            Protocol::Resp2 => self.header(b'*', 2 * n),
        }
    }

    /// The header of a set of `n` values: in RESP2 an array.
    pub fn set(&mut self, n: usize) {
        match self.protocol {
            Protocol::Resp3 => self.header(b'~', n),
            Protocol::Resp2 => self.header(b'*', n),
        }
    }

    /// The header of a push of `n` values: in RESP2 an array.
    pub fn push(&mut self, n: usize) {
        match self.protocol {
            Protocol::Resp3 => self.header(b'>', n),
            Protocol::Resp2 => self.header(b'*', n),
        }
    }

    /// A boolean: in RESP2 the integer 1 or 0.
    pub fn boolean(&mut self, b: bool) {
        match self.protocol {
            Protocol::Resp3 => self.buf.put_slice(if b { b"#t\r\n" } else { b"#f\r\n" }),
            Protocol::Resp2 => self.integer(i64::from(b)),
        }
    }

    /// A double, written so it parses back to the same value (`inf`,
    /// `-inf` and `nan` for the rest): in RESP2 as a bulk string.
    pub fn double(&mut self, d: f64) {
        let text = if d.is_nan() {
            "nan".to_owned()
        } else if d.is_infinite() {
            if d > 0.0 { "inf" } else { "-inf" }.to_owned()
        } else {
            format!("{d:?}")
        };
        match self.protocol {
            Protocol::Resp3 => self.line(b',', text.as_bytes()),
            Protocol::Resp2 => self.bulk(text.as_bytes()),
        }
    }

    /// A big number, given as its decimal digits: in RESP2 a bulk string.
    pub fn big_number(&mut self, digits: &str) {
        match self.protocol {
            Protocol::Resp3 => self.line(b'(', digits.as_bytes()),
            Protocol::Resp2 => self.bulk(digits.as_bytes()),
        }
    }

    /// A verbatim string with its three-letter format (`txt`, `mkd`): in
    /// RESP2 a bulk string of the text alone.
    pub fn verbatim(&mut self, format: [u8; 3], text: &[u8]) {
        match self.protocol {
            Protocol::Resp3 => {
                self.header(b'=', text.len() + 4);
                self.buf.put_slice(&format);
                self.buf.put_u8(b':');
                self.buf.put_slice(text);
                self.buf.put_slice(b"\r\n");
            }
            Protocol::Resp2 => self.bulk(text),
        }
    }

    /// Any [`Value`], aggregates and all.
    pub fn value(&mut self, v: &Value) {
        match v {
            Value::Simple(s) => self.line(b'+', s),
            Value::Error(s) => self.line(b'-', s),
            Value::Integer(n) => self.integer(*n),
            Value::Bulk(b) => self.bulk(b),
            Value::Null => self.null(),
            Value::Boolean(b) => self.boolean(*b),
            Value::Double(d) => self.double(*d),
            Value::BigNumber(s) => match self.protocol {
                Protocol::Resp3 => self.line(b'(', s),
                Protocol::Resp2 => self.bulk(s),
            },
            Value::Verbatim(format, text) => self.verbatim(*format, text),
            Value::Array(items) => {
                self.array(items.len());
                items.iter().for_each(|v| self.value(v));
            }
            Value::Set(items) => {
                self.set(items.len());
                items.iter().for_each(|v| self.value(v));
            }
            Value::Push(items) => {
                self.push(items.len());
                items.iter().for_each(|v| self.value(v));
            }
            Value::Map(pairs) => {
                self.map(pairs.len());
                for (k, v) in pairs {
                    self.value(k);
                    self.value(v);
                }
            }
        }
    }

    fn line(&mut self, tag: u8, s: &[u8]) {
        self.buf.reserve(s.len() + 3);
        self.buf.put_u8(tag);
        if s.iter().any(|&b| b == b'\r' || b == b'\n') {
            self.buf.extend(
                s.iter()
                    .map(|&b| if b == b'\r' || b == b'\n' { b' ' } else { b }),
            );
        } else {
            self.buf.put_slice(s);
        }
        self.buf.put_slice(b"\r\n");
    }

    fn blob(&mut self, tag: u8, b: &[u8]) {
        self.buf.reserve(b.len() + 16);
        self.header(tag, b.len());
        self.buf.put_slice(b);
        self.buf.put_slice(b"\r\n");
    }

    fn header(&mut self, tag: u8, n: usize) {
        self.buf.put_u8(tag);
        put_u64(self.buf, n as u64);
        self.buf.put_slice(b"\r\n");
    }
}

fn put_u64(buf: &mut BytesMut, mut n: u64) {
    let mut tmp = [0u8; 20];
    let mut i = tmp.len();
    loop {
        i -= 1;
        tmp[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    buf.put_slice(&tmp[i..]);
}

fn put_i64(buf: &mut BytesMut, n: i64) {
    if n < 0 {
        buf.put_u8(b'-');
    }
    put_u64(buf, n.unsigned_abs());
}

/// A decoded answer. See the [module documentation](self#answers).
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// `+`
    Simple(Vec<u8>),
    /// `-`, or a RESP3 blob error `!`.
    Error(Vec<u8>),
    /// `:`
    Integer(i64),
    /// `$`
    Bulk(Vec<u8>),
    /// `_`, or RESP2's null bulk string `$-1` or null array `*-1`.
    Null,
    /// `#`
    Boolean(bool),
    /// `,`
    Double(f64),
    /// `(`, its digits.
    BigNumber(Vec<u8>),
    /// `=`, its format and text.
    Verbatim([u8; 3], Vec<u8>),
    /// `*`
    Array(Vec<Value>),
    /// `~`
    Set(Vec<Value>),
    /// `>`
    Push(Vec<Value>),
    /// `%`
    Map(Vec<(Value, Value)>),
}

impl Value {
    /// Decodes the answer at the start of `input`, returning it with how
    /// many bytes it took, or `None` when it has not all arrived.
    /// Aggregates hold at most [`Limits::max_args`] elements, strings at
    /// most [`Limits::max_bulk`] bytes and lines at most
    /// [`Limits::max_inline`]. Attributes (`|`) are read and dropped.
    pub fn decode(input: &[u8], limits: &Limits) -> Result<Option<(Value, usize)>, ProtocolError> {
        let mut pos = 0;
        match decode_at(input, &mut pos, limits, 0)? {
            Some(v) => Ok(Some((v, pos))),
            None => Ok(None),
        }
    }
}

/// Reads one line from `*pos`, past its type byte, up to CRLF.
fn read_line<'a>(
    input: &'a [u8],
    pos: &mut usize,
    limits: &Limits,
) -> Result<Option<&'a [u8]>, ProtocolError> {
    let start = *pos + 1;
    match find_crlf(input, start, limits.max_inline, ProtocolError::TooBigInline)? {
        Some(cr) => {
            *pos = cr + 2;
            Ok(Some(&input[start..cr]))
        }
        None => Ok(None),
    }
}

fn decode_at(
    input: &[u8],
    pos: &mut usize,
    limits: &Limits,
    depth: usize,
) -> Result<Option<Value>, ProtocolError> {
    if depth > MAX_DEPTH {
        return Err(ProtocolError::TooDeep);
    }
    let Some(&tag) = input.get(*pos) else {
        return Ok(None);
    };
    let Some(line) = read_line(input, pos, limits)? else {
        return Ok(None);
    };
    let int = |line: &[u8]| parse_int(line).ok_or(ProtocolError::InvalidValue);
    let count = |line: &[u8]| -> Result<Option<usize>, ProtocolError> {
        match parse_int(line).ok_or(ProtocolError::InvalidMultibulkLength)? {
            -1 => Ok(None),
            n if n < 0 || n > limits.max_args as i64 => Err(ProtocolError::InvalidMultibulkLength),
            n => Ok(Some(n as usize)),
        }
    };
    let value = match tag {
        b'+' => Value::Simple(line.to_vec()),
        b'-' => Value::Error(line.to_vec()),
        b':' => Value::Integer(int(line)?),
        b'_' if line.is_empty() => Value::Null,
        b'_' => return Err(ProtocolError::InvalidValue),
        b'#' => match line {
            b"t" => Value::Boolean(true),
            b"f" => Value::Boolean(false),
            _ => return Err(ProtocolError::InvalidValue),
        },
        b',' => Value::Double(parse_double(line)?),
        b'(' => {
            let digits = line.strip_prefix(b"-").unwrap_or(line);
            if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
                return Err(ProtocolError::InvalidValue);
            }
            Value::BigNumber(line.to_vec())
        }
        b'$' | b'!' | b'=' => {
            let len = match parse_int(line).ok_or(ProtocolError::InvalidBulkLength)? {
                -1 if tag == b'$' => return Ok(Some(Value::Null)),
                n if n < 0 || n > limits.max_bulk as i64 => {
                    return Err(ProtocolError::InvalidBulkLength);
                }
                n => n as usize,
            };
            let start = *pos;
            if input.len() < start + len + 2 {
                return Ok(None);
            }
            if &input[start + len..start + len + 2] != b"\r\n" {
                return Err(ProtocolError::ExpectedCrlf);
            }
            *pos = start + len + 2;
            let body = &input[start..start + len];
            match tag {
                b'$' => Value::Bulk(body.to_vec()),
                b'!' => Value::Error(body.to_vec()),
                _ => match body {
                    [a, b, c, b':', text @ ..] => Value::Verbatim([*a, *b, *c], text.to_vec()),
                    _ => return Err(ProtocolError::InvalidValue),
                },
            }
        }
        b'*' | b'~' | b'>' => {
            let Some(n) = count(line)? else {
                return if tag == b'*' {
                    Ok(Some(Value::Null))
                } else {
                    Err(ProtocolError::InvalidMultibulkLength)
                };
            };
            let mut items = Vec::with_capacity(n.min(16));
            for _ in 0..n {
                match decode_at(input, pos, limits, depth + 1)? {
                    Some(v) => items.push(v),
                    None => return Ok(None),
                }
            }
            match tag {
                b'*' => Value::Array(items),
                b'~' => Value::Set(items),
                _ => Value::Push(items),
            }
        }
        b'%' | b'|' => {
            let n = count(line)?.ok_or(ProtocolError::InvalidMultibulkLength)?;
            let mut pairs = Vec::with_capacity(n.min(16));
            for _ in 0..n {
                let Some(k) = decode_at(input, pos, limits, depth + 1)? else {
                    return Ok(None);
                };
                let Some(v) = decode_at(input, pos, limits, depth + 1)? else {
                    return Ok(None);
                };
                pairs.push((k, v));
            }
            if tag == b'|' {
                // Attributes describe the value after them; it is the answer.
                return decode_at(input, pos, limits, depth + 1);
            }
            Value::Map(pairs)
        }
        other => return Err(ProtocolError::UnknownType(other)),
    };
    Ok(Some(value))
}

fn parse_double(line: &[u8]) -> Result<f64, ProtocolError> {
    let s = std::str::from_utf8(line).map_err(|_| ProtocolError::InvalidValue)?;
    match s {
        "inf" | "+inf" => Ok(f64::INFINITY),
        "-inf" => Ok(f64::NEG_INFINITY),
        "nan" | "-nan" => Ok(f64::NAN),
        _ if s
            .bytes()
            .any(|b| b.is_ascii_alphabetic() && b != b'e' && b != b'E') =>
        {
            Err(ProtocolError::InvalidValue)
        }
        _ => s.parse().map_err(|_| ProtocolError::InvalidValue),
    }
}

/// The user and password a connection must present, with `AUTH` or
/// `HELLO ... AUTH`, before any other command.
#[derive(Clone, PartialEq, Eq)]
pub struct Credentials {
    /// The user name, `default` for `AUTH password`.
    pub username: String,
    /// The password.
    pub password: String,
}

impl fmt::Debug for Credentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credentials")
            .field("username", &self.username)
            .finish_non_exhaustive()
    }
}

impl Credentials {
    /// Credentials for the `default` user, which `AUTH password` names.
    pub fn password(password: impl Into<String>) -> Credentials {
        Credentials {
            username: "default".to_owned(),
            password: password.into(),
        }
    }

    fn matches(&self, username: &[u8], password: &[u8]) -> bool {
        // Both are compared whole, so the time taken does not say how
        // much of either matched.
        ct_eq(self.username.as_bytes(), username) & ct_eq(self.password.as_bytes(), password)
    }
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = u8::from(a.len() != b.len());
    for i in 0..a.len().max(b.len()) {
        diff |= a.get(i).copied().unwrap_or(0) ^ b.get(i).copied().unwrap_or(0);
    }
    diff == 0
}

const NOAUTH: &str = "NOAUTH Authentication required.";
const WRONGPASS: &str = "WRONGPASS invalid username-password pair or user is disabled.";
const NO_PASSWORD: &str = "ERR AUTH <password> called without any password configured for the \
    default user. Are you sure your configuration is correct?";

/// One connection's state: its protocol, name, whether it has
/// authenticated, and the transaction it is queueing.
#[derive(Debug, Clone)]
pub struct Session {
    id: u64,
    protocol: Protocol,
    name: Option<Vec<u8>>,
    authenticated: bool,
    credentials: Option<Arc<Credentials>>,
    multi: Option<Transaction>,
}

/// The commands queued after `MULTI`: their arguments' bytes in one
/// buffer, each argument's place in it, and each command's arguments.
#[derive(Debug, Clone, Default)]
struct Transaction {
    data: Vec<u8>,
    ranges: Vec<Range<usize>>,
    commands: Vec<Range<usize>>,
    failed: bool,
}

/// What a queued argument costs against [`Limits::max_query`] besides
/// its bytes: its place in the queue.
const QUEUED_ARG_COST: usize = std::mem::size_of::<Range<usize>>();

impl Transaction {
    /// Queues `cmd`, unless the queue would pass `max` bytes.
    fn queue(&mut self, cmd: &Command<'_>, max: usize) -> bool {
        let cost: usize = cmd.args().map(|a| a.len() + QUEUED_ARG_COST).sum();
        let held = self.data.len() + (self.ranges.len() + self.commands.len()) * QUEUED_ARG_COST;
        if held + cost + QUEUED_ARG_COST > max {
            return false;
        }
        let first = self.ranges.len();
        for a in cmd.args() {
            let start = self.data.len();
            self.data.extend_from_slice(a);
            self.ranges.push(start..self.data.len());
        }
        self.commands.push(first..self.ranges.len());
        true
    }
}

impl Session {
    /// A new connection, number `id`, in RESP2. With `credentials` it
    /// must authenticate before anything but `HELLO`, `AUTH` and `QUIT`.
    pub fn new(id: u64, credentials: Option<Arc<Credentials>>) -> Session {
        Session {
            id,
            protocol: Protocol::Resp2,
            name: None,
            authenticated: credentials.is_none(),
            credentials,
            multi: None,
        }
    }

    /// The connection's number, as `HELLO` and `CLIENT ID` report it.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The protocol the connection speaks.
    pub fn protocol(&self) -> Protocol {
        self.protocol
    }

    /// The name given by `HELLO ... SETNAME` or `CLIENT SETNAME`.
    pub fn name(&self) -> Option<&[u8]> {
        self.name.as_deref()
    }

    /// Names the connection, or clears its name with an empty one. A name
    /// with a space, newline or other character outside `!` to `~` is
    /// refused with Redis's error.
    pub fn set_name(&mut self, name: &[u8]) -> Result<(), &'static str> {
        if name.iter().any(|&b| !(b'!'..=b'~').contains(&b)) {
            return Err("ERR Client names cannot contain spaces, newlines or special characters.");
        }
        self.name = (!name.is_empty()).then(|| name.to_vec());
        Ok(())
    }

    /// Whether the connection may run commands.
    pub fn authenticated(&self) -> bool {
        self.authenticated
    }

    /// Whether the connection is queueing a transaction, after `MULTI`.
    pub fn in_transaction(&self) -> bool {
        self.multi.is_some()
    }

    /// Answers `AUTH [username] password`.
    pub fn auth(&mut self, cmd: &Command<'_>, out: &mut Encoder<'_>) {
        let (username, password) = match (cmd.len(), cmd.arg(1), cmd.arg(2)) {
            (2, Some(p), _) => (None, p),
            (3, Some(u), Some(p)) => (Some(u), p),
            _ => return out.error("ERR wrong number of arguments for 'auth' command"),
        };
        if username.is_none() && self.credentials.is_none() {
            return out.error(NO_PASSWORD);
        }
        match self.check(username.unwrap_or(b"default"), password) {
            Ok(()) => out.simple("OK"),
            Err(e) => out.error(e),
        }
    }

    fn check(&mut self, username: &[u8], password: &[u8]) -> Result<(), &'static str> {
        let ok = match &self.credentials {
            Some(c) => c.matches(username, password),
            // A server without a password has only the default user, and
            // it takes any password, as Redis's `nopass` default user does.
            None => username == b"default",
        };
        if ok {
            self.authenticated = true;
            Ok(())
        } else {
            Err(WRONGPASS)
        }
    }

    /// Answers `HELLO [protover [AUTH username password] [SETNAME
    /// clientname]]`, in the protocol it switches to.
    pub fn hello(&mut self, cmd: &Command<'_>, out: &mut BytesMut) {
        if let Err(e) = self.negotiate(cmd) {
            return Encoder::new(out, self.protocol).error(e);
        }
        let mut out = Encoder::new(out, self.protocol);
        out.map(7);
        out.bulk(b"server");
        out.bulk(b"edgefront");
        out.bulk(b"version");
        out.bulk(REDIS_VERSION.as_bytes());
        out.bulk(b"proto");
        out.integer(self.protocol.version());
        out.bulk(b"id");
        out.integer(self.id as i64);
        out.bulk(b"mode");
        out.bulk(b"standalone");
        out.bulk(b"role");
        out.bulk(b"master");
        out.bulk(b"modules");
        out.array(0);
    }

    fn negotiate(&mut self, cmd: &Command<'_>) -> Result<(), &'static str> {
        let Some(version) = cmd.arg(1) else {
            return if self.authenticated {
                Ok(())
            } else {
                Err(NOAUTH_HELLO)
            };
        };
        let protocol = match parse_int(version) {
            Some(2) => Protocol::Resp2,
            Some(3) => Protocol::Resp3,
            Some(_) => return Err("NOPROTO sorry, this protocol version is not supported."),
            None => return Err("ERR Protocol version is not an integer or out of range"),
        };
        let (mut auth, mut name) = (None, None);
        let mut i = 2;
        while let Some(option) = cmd.arg(i) {
            match (cmd.arg(i + 1), cmd.arg(i + 2)) {
                (Some(u), Some(p)) if option.eq_ignore_ascii_case(b"AUTH") => {
                    auth = Some((u, p));
                    i += 3;
                }
                (Some(n), _) if option.eq_ignore_ascii_case(b"SETNAME") => {
                    name = Some(n);
                    i += 2;
                }
                _ => return Err("ERR Syntax error in HELLO option"),
            }
        }
        match auth {
            Some((u, p)) => self.check(u, p)?,
            None if !self.authenticated => return Err(NOAUTH_HELLO),
            None => {}
        }
        if let Some(n) = name {
            self.set_name(n)?;
        }
        self.protocol = protocol;
        Ok(())
    }
}

const NOAUTH_HELLO: &str = "NOAUTH HELLO must be called with the client already authenticated, \
    otherwise the HELLO <proto> AUTH <user> <pass> option can be used to authenticate the client \
    and select the RESP protocol version at the same time";

/// Answers the commands of a connection that [`serve`] does not answer
/// itself.
pub trait CommandHandler {
    /// Answers `cmd`, which has at least one argument, with exactly one
    /// value written to `out`.
    fn call(&self, session: &mut Session, cmd: &Command<'_>, out: &mut Encoder<'_>);

    /// Whether `cmd` may be queued in a transaction, or the error that
    /// refuses it (an unknown command, the wrong number of arguments), as
    /// Redis checks a command before answering `QUEUED`. By default every
    /// command may.
    fn check(&self, cmd: &Command<'_>) -> Result<(), String> {
        let _ = cmd;
        Ok(())
    }
}

impl<F> CommandHandler for F
where
    F: Fn(&mut Session, &Command<'_>, &mut Encoder<'_>),
{
    fn call(&self, session: &mut Session, cmd: &Command<'_>, out: &mut Encoder<'_>) {
        self(session, cmd, out)
    }
}

/// Why [`serve`] closed a connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Close {
    /// The client closed its side.
    Eof,
    /// The client sent `QUIT`.
    Quit,
    /// The client sent something that cannot be framed; it was told why.
    Protocol(ProtocolError),
}

/// What [`serve`] did on one connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Commands answered, empty requests not counted.
    pub commands: u64,
    /// Why the connection closed.
    pub close: Close,
}

/// Serves the Redis protocol on one connection until the client closes
/// it, sends `QUIT` or breaks the protocol, answering `HELLO`, `AUTH` and
/// `QUIT` itself and every other command with `handler`. See the [module
/// documentation](self#pipelining).
///
/// The error is the socket's, from a read or write.
pub async fn serve<S, H>(
    mut io: S,
    session: &mut Session,
    handler: &H,
    limits: &Limits,
) -> io::Result<Report>
where
    S: AsyncRead + AsyncWrite + Unpin,
    H: CommandHandler + ?Sized,
{
    let mut decoder = Decoder::new(limits.clone());
    let mut input = BytesMut::with_capacity(limits.read_chunk.min(limits.max_query));
    let mut out = BytesMut::with_capacity(limits.flush_bytes.min(16 * 1024));
    let mut commands = 0;
    loop {
        let mut used = 0;
        let mut close = None;
        loop {
            match decoder.next(&input[used..]) {
                Ok(Some((cmd, n))) => {
                    used += n;
                    if cmd.is_empty() {
                        continue;
                    }
                    commands += 1;
                    if dispatch(session, handler, &cmd, &mut out, limits) {
                        close = Some(Close::Quit);
                        break;
                    }
                    if out.len() >= limits.flush_bytes {
                        io.write_all(&out).await?;
                        out.clear();
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    close = Some(Close::Protocol(e));
                    break;
                }
            }
        }
        input.advance(used);
        let room = limits.max_query.saturating_sub(input.len());
        if close.is_none() && room == 0 {
            close = Some(Close::Protocol(ProtocolError::QueryBufferLimit));
        }
        if let Some(Close::Protocol(e)) = &close {
            Encoder::new(&mut out, session.protocol).error(&format!("ERR {e}"));
        }
        if !out.is_empty() {
            io.write_all(&out).await?;
            out.clear();
        }
        if let Some(close) = close {
            io.shutdown().await?;
            return Ok(Report { commands, close });
        }
        let want = room.min(limits.read_chunk);
        input.reserve(want);
        if io.read_buf(&mut (&mut input).limit(want)).await? == 0 {
            return Ok(Report {
                commands,
                close: Close::Eof,
            });
        }
    }
}

/// Answers one command, returning whether the connection is to close.
fn dispatch<H>(
    session: &mut Session,
    handler: &H,
    cmd: &Command<'_>,
    out: &mut BytesMut,
    limits: &Limits,
) -> bool
where
    H: CommandHandler + ?Sized,
{
    if cmd.is("QUIT") {
        Encoder::new(out, session.protocol).simple("OK");
        return true;
    }
    if session.multi.is_some() {
        queue(session, handler, cmd, out, limits);
        return false;
    }
    if cmd.is("HELLO") {
        session.hello(cmd, out);
        return false;
    }
    let mut enc = Encoder::new(out, session.protocol);
    if cmd.is("AUTH") {
        session.auth(cmd, &mut enc);
    } else if !session.authenticated {
        enc.error(NOAUTH);
    } else if cmd.is("MULTI") {
        if cmd.len() == 1 {
            session.multi = Some(Transaction::default());
            enc.simple("OK");
        } else {
            enc.error("ERR wrong number of arguments for 'multi' command");
        }
    } else if cmd.is("EXEC") {
        enc.error("ERR EXEC without MULTI");
    } else if cmd.is("DISCARD") {
        enc.error("ERR DISCARD without MULTI");
    } else {
        handler.call(session, cmd, &mut enc);
    }
    false
}

/// Answers a command sent after `MULTI`: `EXEC` and `DISCARD` end the
/// transaction, anything else is queued or refused.
fn queue<H>(
    session: &mut Session,
    handler: &H,
    cmd: &Command<'_>,
    out: &mut BytesMut,
    limits: &Limits,
) where
    H: CommandHandler + ?Sized,
{
    let protocol = session.protocol;
    let mut enc = Encoder::new(out, protocol);
    if cmd.is("EXEC") || cmd.is("DISCARD") {
        if cmd.len() != 1 {
            let name = if cmd.is("EXEC") { "exec" } else { "discard" };
            return fail(
                session,
                &mut enc,
                &format!("ERR wrong number of arguments for '{name}' command"),
            );
        }
        let Some(tx) = session.multi.take() else {
            return;
        };
        if cmd.is("DISCARD") {
            return enc.simple("OK");
        }
        if tx.failed {
            return enc.error("EXECABORT Transaction discarded because of previous errors.");
        }
        enc.array(tx.commands.len());
        for r in &tx.commands {
            let queued = Command {
                data: &tx.data,
                ranges: &tx.ranges[r.clone()],
            };
            handler.call(session, &queued, &mut Encoder::new(out, session.protocol));
        }
        return;
    }
    let refused = if cmd.is("MULTI") {
        Some("ERR MULTI calls can not be nested".to_owned())
    } else if cmd.is("WATCH") {
        Some("ERR WATCH inside MULTI is not allowed".to_owned())
    } else if cmd.is("HELLO") || cmd.is("AUTH") {
        Some("ERR Command not allowed inside a transaction".to_owned())
    } else {
        handler.check(cmd).err()
    };
    if let Some(e) = refused {
        return fail(session, &mut enc, &e);
    }
    let queued = session
        .multi
        .as_mut()
        .is_some_and(|tx| tx.queue(cmd, limits.max_query));
    if queued {
        enc.simple("QUEUED");
    } else {
        fail(
            session,
            &mut enc,
            "ERR Transaction too large: the queued commands would pass the query buffer limit",
        );
    }
}

/// Refuses a command in a transaction with `message`, so that `EXEC`
/// aborts it.
fn fail(session: &mut Session, out: &mut Encoder<'_>, message: &str) {
    if let Some(tx) = session.multi.as_mut() {
        tx.failed = true;
    }
    out.error(message);
}

#[cfg(test)]
mod tests;
