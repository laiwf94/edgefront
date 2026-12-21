//! Fuzzes the Redis front end's wire layer: `resp::Decoder` on requests,
//! `resp::Value::decode` on answers, and `resp::serve` running a whole
//! connection against `RedisCommands`, under limits the input picks.
//!
//! The input is an 8-byte header and then the bytes a client sends:
//!
//! | byte | picks |
//! |---|---|
//! | 0 | bit 0: the connection must authenticate (password `pw`); bit 1: the default limits, ignoring bytes 1 to 6 |
//! | 1 | `max_args`, 0 to 16 |
//! | 2 | `max_bulk`, 0 to 255 |
//! | 3 | `max_inline`, 0 to 255 |
//! | 4 | `max_query`, 1 to 1,021 |
//! | 5 | `read_chunk`, 1 to 64 |
//! | 6 | `flush_bytes`, 0 to 255 |
//! | 7 | the seed for the sizes the stream arrives in |
//!
//! Every input must:
//!
//! - decode without panicking into commands that keep to the limits: at
//!   most `max_args` arguments of at most `max_bulk` bytes from a
//!   multibulk request, a line of at most `max_inline` bytes from an inline
//!   one, each command taking at least one byte;
//! - decode into the same commands, ending in the same error or the same
//!   wait for more, whether the bytes arrive at once or a few at a time;
//! - make the decoder allocate no more than the bytes it was given and the
//!   limits allow, whatever lengths and counts the input declares: its
//!   peak heap is checked with a counting allocator;
//! - read as answers with `Value::decode` within a heap linear in the
//!   input, and each answer must write back with `Encoder` in RESP3 and
//!   RESP2 as bytes that decode, RESP3's into an answer that writes the
//!   same bytes again;
//! - be served by `serve` without the future ever waiting (its socket is
//!   always ready), answering exactly one well-formed answer per command it
//!   counts plus the protocol error it closes with, closing for the reason
//!   the decoder gives (end of stream, the decoder's own error, `QUIT` as
//!   the last command it counted, or the query buffer limit), and writing
//!   the same bytes whatever sizes the stream arrives in.
//!
//! CI runs it with `-timeout=10`, so a decode that loops or goes quadratic
//! fails as a timeout.

#![no_main]

use std::alloc::{GlobalAlloc, Layout, System};
use std::future::Future;
use std::io;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::task::{Context, Poll, Waker};

use bytes::BytesMut;
use edgefront_limiter::clock::Clock;
use edgefront_limiter::service::resp::{
    Close, Credentials, Decoder, Encoder, Limits, Protocol, ProtocolError, Report, Session, Value,
    serve,
};
use edgefront_limiter::service::resp_cmds::{KeyspaceOptions, RedisCommands};
use libfuzzer_sys::fuzz_target;
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// Counts the heap in use and its peak, so a check can measure what one
/// call allocated at most.
struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

fn grew(by: usize) {
    let live = LIVE.fetch_add(by, Ordering::Relaxed) + by;
    PEAK.fetch_max(live, Ordering::Relaxed);
}

// SAFETY: every call is passed to the system allocator unchanged; the
// counters only observe sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(layout) };
        if !p.is_null() {
            grew(layout.size());
        }
        p
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let p = unsafe { System.realloc(ptr, layout, new_size) };
        if !p.is_null() {
            if new_size >= layout.size() {
                grew(new_size - layout.size());
            } else {
                LIVE.fetch_sub(layout.size() - new_size, Ordering::Relaxed);
            }
        }
        p
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// Runs `f`, returning its result and the most heap it held at once
/// beyond what was live when it started.
fn peak_heap<R>(f: impl FnOnce() -> R) -> (R, usize) {
    let base = LIVE.load(Ordering::Relaxed);
    PEAK.store(base, Ordering::Relaxed);
    let r = f();
    (r, PEAK.load(Ordering::Relaxed) - base)
}

/// Slack for what the allocator rounds and a few small fixed buffers.
const SLACK: usize = 4096;

fuzz_target!(|data: &[u8]| {
    let Some((header, body)) = data.split_first_chunk::<8>() else {
        return;
    };
    let limits = if header[0] & 2 != 0 {
        Limits::default()
    } else {
        Limits {
            max_args: usize::from(header[1] % 17),
            max_bulk: usize::from(header[2]),
            max_inline: usize::from(header[3]),
            max_query: usize::from(header[4]) * 4 + 1,
            read_chunk: usize::from(header[5] % 64) + 1,
            flush_bytes: usize::from(header[6]),
        }
    };
    let seed = header[7];

    let whole = decode_whole(body, &limits);
    let pieces = decode_in_pieces(body, &limits, seed);
    assert_eq!(whole, pieces, "decoded differently in pieces");
    check_decoder_heap(body, &limits);

    check_answers(body, &limits);

    let credentials = (header[0] & 1 != 0).then(|| Arc::new(Credentials::password("pw")));
    let at_once = run_serve(body, &limits, credentials.clone(), None);
    let in_pieces = run_serve(body, &limits, credentials, Some(seed));
    assert_eq!(at_once, in_pieces, "served differently in pieces");
    check_served(&at_once, &whole, body.len(), &limits);
});

/// What the decoder made of a stream: each command's arguments and how
/// many bytes it took, then how the stream ended.
#[derive(Debug, PartialEq)]
struct Decoded {
    commands: Vec<Vec<Vec<u8>>>,
    taken: Vec<usize>,
    end: Result<(), ProtocolError>,
}

/// Decodes `body` given all at once, checking each command against the
/// limits.
fn decode_whole(body: &[u8], limits: &Limits) -> Decoded {
    let mut decoder = Decoder::new(limits.clone());
    let mut commands = Vec::new();
    let mut taken = Vec::new();
    let mut used = 0;
    loop {
        match decoder.next(&body[used..]) {
            Ok(Some((cmd, n))) => {
                assert!(n >= 1 && n <= body.len() - used, "took {n} bytes");
                let multibulk = body[used] == b'*';
                if multibulk {
                    assert!(cmd.len() <= limits.max_args, "{} arguments", cmd.len());
                    for a in cmd.args() {
                        assert!(a.len() <= limits.max_bulk, "argument of {}", a.len());
                    }
                } else {
                    // The line, less its newline (and CR), is the longest
                    // an inline command's arguments can be together.
                    assert!(n - 1 <= limits.max_inline, "inline line of {n}");
                    let total: usize = cmd.args().map(<[u8]>::len).sum();
                    assert!(total < n);
                }
                assert_eq!(cmd.name(), cmd.arg(0).unwrap_or_default());
                commands.push(cmd.args().map(<[u8]>::to_vec).collect());
                taken.push(n);
                used += n;
            }
            Ok(None) => {
                return Decoded {
                    commands,
                    taken,
                    end: Ok(()),
                };
            }
            Err(e) => {
                return Decoded {
                    commands,
                    taken,
                    end: Err(e),
                };
            }
        }
    }
}

/// Sizes from 1 to 16 bytes, picked by an xorshift from `seed`.
struct Pieces(u32);

impl Pieces {
    fn new(seed: u8) -> Pieces {
        Pieces(u32::from(seed).wrapping_mul(0x9e37_79b9) | 1)
    }

    fn next(&mut self) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 % 16) as usize + 1
    }
}

/// Decodes `body` arriving a few bytes at a time, keeping the bytes not
/// yet decoded and calling again when more arrive, as `serve` does.
fn decode_in_pieces(body: &[u8], limits: &Limits, seed: u8) -> Decoded {
    let mut decoder = Decoder::new(limits.clone());
    let mut sizes = Pieces::new(seed);
    let mut held = Vec::new();
    let mut commands = Vec::new();
    let mut taken = Vec::new();
    let mut fed = 0;
    while fed < body.len() {
        let n = sizes.next().min(body.len() - fed);
        held.extend_from_slice(&body[fed..fed + n]);
        fed += n;
        loop {
            match decoder.next(&held) {
                Ok(Some((cmd, n))) => {
                    commands.push(cmd.args().map(<[u8]>::to_vec).collect());
                    taken.push(n);
                    held.drain(..n);
                }
                Ok(None) => break,
                Err(e) => {
                    return Decoded {
                        commands,
                        taken,
                        end: Err(e),
                    };
                }
            }
        }
    }
    Decoded {
        commands,
        taken,
        end: Ok(()),
    }
}

/// The most heap a decoder may hold having read `len` bytes: argument
/// places (16 bytes each, at most doubled by growth) for at most one
/// argument per two bytes, and an inline line's unescaped bytes, at most
/// doubled by growth.
fn decoder_bound(len: usize, limits: &Limits) -> usize {
    let place = std::mem::size_of::<std::ops::Range<usize>>();
    let by_input = 2 * place * (len / 2 + 4) + 2 * len;
    // And never more than the limits allow, whatever the input: a
    // multibulk command has at most max_args places, an inline line at
    // most max_inline bytes and so at most one place per two of them.
    let args = limits.max_args.max(limits.max_inline / 2 + 1);
    let by_limits = 2 * place * (args + 4) + 2 * limits.max_inline;
    by_input.min(by_limits)
}

/// Checks the decoder's own heap, its commands dropped as they come.
fn check_decoder_heap(body: &[u8], limits: &Limits) {
    let mut decoder = Decoder::new(limits.clone());
    let (_, peak) = peak_heap(|| {
        let mut used = 0;
        while let Ok(Some((_, n))) = decoder.next(&body[used..]) {
            used += n;
        }
    });
    let bound = decoder_bound(body.len(), limits) + SLACK;
    assert!(
        peak <= bound,
        "the decoder held {peak} bytes for {} of input (bound {bound})",
        body.len()
    );
}

/// Limits under which every answer `Encoder` writes from a decoded one
/// reads back: lines and strings as long as the input, with room for a
/// double written out in full.
fn generous(len: usize) -> Limits {
    Limits {
        max_args: len + 1,
        max_bulk: len + 64,
        max_inline: len + 64,
        ..Limits::default()
    }
}

fn encode(v: &Value, protocol: Protocol) -> BytesMut {
    let mut buf = BytesMut::new();
    Encoder::new(&mut buf, protocol).value(v);
    buf
}

/// Reads `body` as a stream of answers, as a client of the protocol does.
fn check_answers(body: &[u8], limits: &Limits) {
    // A value (an element, a map pair) at most doubled by growth per
    // three bytes, and up to 16 pairs reserved per four-byte aggregate
    // header, plus the strings copied out.
    let pair = std::mem::size_of::<(Value, Value)>();
    let bound = body.len() * (4 * pair + 2 * pair / 3 + 1) + SLACK;
    let mut used = 0;
    loop {
        let (r, peak) = peak_heap(|| Value::decode(&body[used..], limits));
        assert!(
            peak <= bound,
            "decoding an answer held {peak} bytes for {} of input",
            body.len()
        );
        let Ok(Some((v, n))) = r else {
            return;
        };
        assert!(n >= 3 && n <= body.len() - used, "took {n} bytes");
        used += n;
        let three = encode(&v, Protocol::Resp3);
        let room = generous(three.len());
        let (again, m) = Value::decode(&three, &room)
            .expect("RESP3 written from an answer reads back")
            .expect("whole");
        assert_eq!(m, three.len());
        assert_eq!(encode(&again, Protocol::Resp3), three);
        let two = encode(&v, Protocol::Resp2);
        let room = generous(two.len());
        let (_, m) = Value::decode(&two, &room)
            .expect("RESP2 written from an answer reads back")
            .expect("whole");
        assert_eq!(m, two.len());
    }
}

/// A socket that is always ready: reads come from the input, in pieces
/// when a seed is given, and writes are kept.
struct Socket<'a> {
    input: &'a [u8],
    pieces: Option<Pieces>,
    written: Vec<u8>,
    shut: bool,
}

impl AsyncRead for Socket<'_> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        assert!(!self.shut, "read after shutdown");
        let piece = self.pieces.as_mut().map_or(usize::MAX, Pieces::next);
        let n = piece.min(buf.remaining()).min(self.input.len());
        let (now, rest) = self.input.split_at(n);
        buf.put_slice(now);
        self.input = rest;
        Poll::Ready(Ok(()))
    }
}

impl AsyncWrite for Socket<'_> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        assert!(!self.shut, "write after shutdown");
        let n = match self.pieces.as_mut() {
            Some(p) => p.next().min(buf.len()),
            None => buf.len(),
        };
        self.written.extend_from_slice(&buf[..n]);
        Poll::Ready(Ok(n))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        self.shut = true;
        Poll::Ready(Ok(()))
    }
}

/// A clock that moves on 37 ms each time it is read, from late 2026, so
/// keys expire within a run and every run reads the same times.
struct Steps(AtomicU64);

impl Clock for Steps {
    fn now_ns(&self) -> u64 {
        self.0.fetch_add(37_000_000, Ordering::Relaxed)
    }
}

/// What `serve` wrote and reported.
#[derive(Debug, PartialEq)]
struct Served {
    written: Vec<u8>,
    report: Report,
    shut: bool,
}

/// Serves `body` as one connection against a fresh keyspace small enough
/// to fill. It has one shard: with more, which shard's share of the memory
/// a key is charged to follows a hash seeded afresh for each keyspace, so
/// two runs of one input would fill at different keys.
fn run_serve(
    body: &[u8],
    limits: &Limits,
    credentials: Option<Arc<Credentials>>,
    seed: Option<u8>,
) -> Served {
    let clock = Arc::new(Steps(AtomicU64::new(1_790_000_000_000_000_000)));
    let handler = RedisCommands::with_clock(
        &KeyspaceOptions {
            max_memory: 4096,
            shards: 1,
        },
        clock,
    );
    let mut socket = Socket {
        input: body,
        pieces: seed.map(Pieces::new),
        written: Vec::new(),
        shut: false,
    };
    let mut session = Session::new(7, credentials);
    let report = {
        let fut = pin!(serve(&mut socket, &mut session, &handler, limits));
        match fut.poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(r) => r.expect("an always-ready socket never fails"),
            Poll::Pending => panic!("serve waited on a socket that is always ready"),
        }
    };
    Served {
        written: socket.written,
        report,
        shut: socket.shut,
    }
}

/// Checks what `serve` did against what the decoder made of the stream.
fn check_served(served: &Served, decoded: &Decoded, len: usize, limits: &Limits) {
    let Served {
        written,
        report,
        shut,
    } = served;
    let mut answers = Vec::new();
    let room = generous(written.len());
    let mut used = 0;
    while used < written.len() {
        let (v, n) = Value::decode(&written[used..], &room)
            .unwrap_or_else(|e| panic!("answer at byte {used} does not read: {e}"))
            .unwrap_or_else(|| panic!("answer at byte {used} is cut short"));
        answers.push(v);
        used += n;
    }
    let commands: Vec<_> = decoded.commands.iter().filter(|c| !c.is_empty()).collect();
    let counted = usize::try_from(report.commands).unwrap();
    let closing_error = usize::from(matches!(report.close, Close::Protocol(_)));
    assert_eq!(answers.len(), counted + closing_error, "{report:?}");
    match &report.close {
        Close::Eof => {
            assert!(!shut, "shut down at the end of the stream");
            assert_eq!(decoded.end, Ok(()));
            assert_eq!(counted, commands.len());
        }
        Close::Quit => {
            assert!(shut);
            assert!(counted >= 1 && counted <= commands.len());
            assert!(commands[counted - 1][0].eq_ignore_ascii_case(b"QUIT"));
            assert!(
                commands[..counted - 1]
                    .iter()
                    .all(|c| !c[0].eq_ignore_ascii_case(b"QUIT"))
            );
        }
        Close::Protocol(e) => {
            assert!(shut);
            assert!(
                commands[..counted]
                    .iter()
                    .all(|c| !c[0].eq_ignore_ascii_case(b"QUIT"))
            );
            let want = Value::Error(format!("ERR {e}").into_bytes());
            assert_eq!(answers.last(), Some(&want));
            if *e == ProtocolError::QueryBufferLimit {
                // serve answered the first `counted` commands and skipped
                // the empty requests after them that fit its buffer, then
                // held a full query buffer of the next: a command or empty
                // request longer than the buffer, or one the decoder never
                // finishes.
                let mut start = 0;
                let mut answered = 0;
                let mut next = None;
                for (c, n) in decoded.commands.iter().zip(&decoded.taken) {
                    if answered == counted && (!c.is_empty() || *n > limits.max_query) {
                        next = Some(*n);
                        break;
                    }
                    answered += usize::from(!c.is_empty());
                    start += n;
                }
                assert_eq!(answered, counted);
                assert!(len - start >= limits.max_query, "{} left", len - start);
                if let Some(n) = next {
                    assert!(n > limits.max_query, "a command of {n} bytes");
                }
            } else {
                assert_eq!(decoded.end.as_ref(), Err(e));
                assert_eq!(counted, commands.len());
            }
        }
    }
}
