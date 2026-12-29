//! Forwarding decisions to the node that owns their key, in batches over
//! UDP.
//!
//! A node that gets a request for a key it does not own (see
//! [`super::ring`]) asks the owner to decide. Decisions bound for the same
//! owner travel together: everything queued for a peer when the sender
//! flushes goes out as one datagram of up to [`MAX_BATCH`] decisions (and
//! at most [`ForwardConfig::max_datagram`] bytes), and the owner answers
//! the whole batch in one datagram. Nothing waits to fill a batch: the
//! driver flushes as soon as it has drained what is queued, so a lone
//! decision goes at once and batches form only under load, when they save
//! the most.
//!
//! # Retries without double counting
//!
//! A batch not answered within [`ForwardConfig::attempt_timeout`] is sent
//! again, the timeout doubling each time, up to [`ForwardConfig::retries`]
//! times; then each of its decisions completes as
//! [`Outcome::TimedOut`], so the caller falls back to deciding locally
//! (the fallback task). A retry is the same datagram with the same batch
//! id, and the owner's [`Responder`] keeps the replies it sent recently by
//! sender and batch id: a batch it has seen is answered from that cache,
//! so a lost reply never takes the tokens twice.
//!
//! # In-flight caps
//!
//! At most [`ForwardConfig::max_in_flight_per_peer`] decisions may be
//! queued or awaiting an answer for one peer, and
//! [`ForwardConfig::max_in_flight`] for all peers together. A decision
//! over either cap is refused at once rather than queued
//! ([`SubmitError`]), so a slow or dead owner costs bounded memory and
//! never adds latency: the caller decides locally instead.
//!
//! # Frames
//!
//! [`Forwarder`] and [`Responder`] are pure state machines over a
//! microsecond clock that produce and consume *frames*, the plaintext
//! messages below; the tests drive them over a simulated network with
//! loss. [`spawn`] drives both on one tokio UDP socket, passing every
//! frame through a [`Seal`]: the cluster's authenticated encryption seals
//! frames on the way out and opens them on the way in (the wire task), and
//! a frame that does not open is dropped before it is parsed.
//!
//! A frame is a 21-byte header, then its entries. Integers are
//! little-endian; `varint` is unsigned LEB128 of at most ten bytes.
//!
//! | field | size | |
//! |---|---|---|
//! | magic | 1 | `0xEF` |
//! | version | 1 | `1` |
//! | kind | 1 | `1` request, `2` reply, `3` charge |
//! | batch | 8 | the sender's batch id, echoed by the reply |
//! | fingerprint | 8 | the sender's [`super::Ring::fingerprint`] |
//! | count | 2 | entries, 1 to [`MAX_BATCH`] |
//!
//! A request entry is a key length (1 byte, 1 to [`MAX_KEY_LEN`]), the
//! key, then `cost`, `tokens`, `period_ns` and `burst` as varints: take
//! `cost` tokens from `key` under the rate `tokens` per `period_ns` with a
//! bucket `burst` deep. A charge has the same entries as a request, but
//! the owner books each `cost` instead of taking it ([`Op::Charge`]): the
//! tokens are owed whether or not the bucket has them, as when a node
//! hands over what it granted from its local budget while the owner was
//! out of reach ([`super::fallback`]). A reply entry is a status byte: `0` allowed or `1`
//! denied, each followed by `granted`, `remaining` and `retry_after_ns` as
//! varints, or one of the [`Refusal`] codes alone. A reply has as many
//! entries as its request, in the same order.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use std::time::Duration;

use crate::gcra::{Decision, Error as GcraError, Rate};
use crate::siphash::{KEY_LEN, siphash13};
use crate::table::{KEY_MAX, Table, TableConfig};

/// Most decisions in one frame.
pub const MAX_BATCH: usize = 256;
/// Longest key a forwarded decision may carry.
pub const MAX_KEY_LEN: usize = 255;
/// Largest frame a UDP datagram over IPv4 can carry.
pub const MAX_DATAGRAM: usize = 65_507;
/// The smallest [`ForwardConfig::max_datagram`]: one entry with the
/// longest key fits.
pub const MIN_DATAGRAM: usize = HEADER_LEN + MAX_REQUEST_ENTRY;
/// Size of a frame's header.
pub const HEADER_LEN: usize = 21;

const MAGIC: u8 = 0xEF;
const VERSION: u8 = 1;
const KIND_REQUEST: u8 = 1;
const KIND_REPLY: u8 = 2;
const KIND_CHARGE: u8 = 3;
const MAX_VARINT: usize = 10;
/// The largest request entry: key length, key, four varints.
const MAX_REQUEST_ENTRY: usize = 1 + MAX_KEY_LEN + 4 * MAX_VARINT;
/// The largest reply entry: status and three varints.
const MAX_REPLY_ENTRY: usize = 1 + 3 * MAX_VARINT;

const STATUS_ALLOWED: u8 = 0;
const STATUS_DENIED: u8 = 1;

// ---------------------------------------------------------------------------
// Items and answers

/// One decision to forward: take `cost` tokens from `key` under `rate`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub key: Vec<u8>,
    pub cost: u64,
    pub rate: Rate,
}

/// What the owner does with an item's cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    /// Take `cost` tokens if the bucket has them, all or nothing: a
    /// decision ([`Forwarder::submit`]).
    Take,
    /// Book `cost` tokens whether the bucket has them or not, going into
    /// debt: tokens already granted elsewhere, owed to the bucket
    /// ([`Forwarder::submit_charge`]). A cost above the burst books the
    /// burst.
    Charge,
}

/// A decision as the owner reads it from a frame, borrowing its key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemRef<'a> {
    pub key: &'a [u8],
    pub cost: u64,
    pub rate: Rate,
    pub op: Op,
}

impl Item {
    /// The item as the owner will see it in a request.
    pub fn view(&self) -> ItemRef<'_> {
        self.view_as(Op::Take)
    }

    /// The item as the owner will see it under `op`.
    pub fn view_as(&self, op: Op) -> ItemRef<'_> {
        ItemRef {
            key: &self.key,
            cost: self.cost,
            rate: self.rate,
            op,
        }
    }
}

/// Why the owner did not decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// The node does not own the key: the sender's ring disagrees with its
    /// own, as it can for a moment while the membership changes.
    NotOwner,
    /// The key is empty.
    InvalidKey,
    /// The rate has zero tokens, period or burst, or is too deep.
    InvalidRate,
    /// The cost is more than the burst, so it can never be granted.
    CostExceedsBurst,
    /// The key is new and the owner has no room for it.
    Full,
    /// The owner is tracking as many distinct rates as it allows.
    TooManyRates,
}

impl Refusal {
    const ALL: [Refusal; 6] = [
        Refusal::NotOwner,
        Refusal::InvalidKey,
        Refusal::InvalidRate,
        Refusal::CostExceedsBurst,
        Refusal::Full,
        Refusal::TooManyRates,
    ];

    /// The refusal's status byte.
    pub fn code(self) -> u8 {
        match self {
            Refusal::NotOwner => 16,
            Refusal::InvalidKey => 17,
            Refusal::InvalidRate => 18,
            Refusal::CostExceedsBurst => 19,
            Refusal::Full => 20,
            Refusal::TooManyRates => 21,
        }
    }

    fn from_code(code: u8) -> Option<Refusal> {
        Refusal::ALL.into_iter().find(|r| r.code() == code)
    }
}

impl From<GcraError> for Refusal {
    fn from(e: GcraError) -> Refusal {
        match e {
            GcraError::InvalidKey => Refusal::InvalidKey,
            GcraError::CostExceedsBurst => Refusal::CostExceedsBurst,
            GcraError::TableFull => Refusal::Full,
            _ => Refusal::InvalidRate,
        }
    }
}

/// The owner's answer to one decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Decided(Decision),
    Refused(Refusal),
}

// ---------------------------------------------------------------------------
// Frames

/// Why a frame was not accepted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    /// Shorter than its header or its entries say.
    Truncated,
    /// Not a frame of this protocol, or of another version.
    BadMagic,
    /// A request where a reply was expected, or the other way round, or an
    /// unknown kind.
    WrongKind,
    /// No entries, or more than [`MAX_BATCH`].
    BadCount,
    /// An entry that does not parse: an empty or over-long key, a varint
    /// over ten bytes or 64 bits, or an unknown status.
    Malformed,
    /// Bytes after the last entry.
    Trailing,
    /// A reply whose entry count is not its request's.
    CountMismatch,
    /// A reply from an address other than the one its batch went to.
    WrongPeer,
    /// A reply to no batch awaiting one: a duplicate, or one that came
    /// after its batch timed out.
    Unknown,
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FrameError::Truncated => "frame truncated",
            FrameError::BadMagic => "not a forwarding frame of this version",
            FrameError::WrongKind => "unexpected frame kind",
            FrameError::BadCount => "entry count out of range",
            FrameError::Malformed => "malformed entry",
            FrameError::Trailing => "bytes after the last entry",
            FrameError::CountMismatch => "reply count differs from its request",
            FrameError::WrongPeer => "reply from an address its batch did not go to",
            FrameError::Unknown => "reply to no batch awaiting one",
        })
    }
}

impl std::error::Error for FrameError {}

/// What a frame is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Request,
    Reply,
    Charge,
}

impl Kind {
    fn code(self) -> u8 {
        match self {
            Kind::Request => KIND_REQUEST,
            Kind::Reply => KIND_REPLY,
            Kind::Charge => KIND_CHARGE,
        }
    }

    /// The operation a request or charge frame's entries ask for.
    fn op(self) -> Option<Op> {
        match self {
            Kind::Request => Some(Op::Take),
            Kind::Charge => Some(Op::Charge),
            Kind::Reply => None,
        }
    }
}

/// A frame's header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub kind: Kind,
    pub batch: u64,
    pub fingerprint: u64,
    pub count: usize,
}

/// Reads a frame's header, checking magic, version, kind and count.
pub fn read_header(frame: &[u8]) -> Result<Header, FrameError> {
    if frame.len() < HEADER_LEN {
        return Err(FrameError::Truncated);
    }
    if frame[0] != MAGIC || frame[1] != VERSION {
        return Err(FrameError::BadMagic);
    }
    let kind = match frame[2] {
        KIND_REQUEST => Kind::Request,
        KIND_REPLY => Kind::Reply,
        KIND_CHARGE => Kind::Charge,
        _ => return Err(FrameError::WrongKind),
    };
    let count = u16::from_le_bytes([frame[19], frame[20]]) as usize;
    if count == 0 || count > MAX_BATCH {
        return Err(FrameError::BadCount);
    }
    Ok(Header {
        kind,
        batch: u64::from_le_bytes(frame[3..11].try_into().unwrap()),
        fingerprint: u64::from_le_bytes(frame[11..19].try_into().unwrap()),
        count,
    })
}

fn put_header(out: &mut Vec<u8>, kind: u8, batch: u64, fingerprint: u64, count: usize) {
    out.extend_from_slice(&[MAGIC, VERSION, kind]);
    out.extend_from_slice(&batch.to_le_bytes());
    out.extend_from_slice(&fingerprint.to_le_bytes());
    out.extend_from_slice(&(count as u16).to_le_bytes());
}

fn put_varint(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

fn varint_len(v: u64) -> usize {
    (64 - (v | 1).leading_zeros() as usize).div_ceil(7)
}

/// A cursor over a frame's entries.
struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Result<u8, FrameError> {
        let b = *self.buf.get(self.pos).ok_or(FrameError::Truncated)?;
        self.pos += 1;
        Ok(b)
    }

    fn bytes(&mut self, n: usize) -> Result<&'a [u8], FrameError> {
        let end = self.pos.checked_add(n).ok_or(FrameError::Truncated)?;
        let s = self.buf.get(self.pos..end).ok_or(FrameError::Truncated)?;
        self.pos = end;
        Ok(s)
    }

    fn varint(&mut self) -> Result<u64, FrameError> {
        let mut v = 0u64;
        for i in 0..MAX_VARINT {
            let b = self.byte()?;
            let part = u64::from(b & 0x7f);
            // The tenth byte holds bit 63 alone.
            if i == MAX_VARINT - 1 && part > 1 {
                return Err(FrameError::Malformed);
            }
            v |= part << (7 * i);
            if b & 0x80 == 0 {
                return Ok(v);
            }
        }
        Err(FrameError::Malformed)
    }

    fn finish(&self) -> Result<(), FrameError> {
        if self.pos == self.buf.len() {
            Ok(())
        } else {
            Err(FrameError::Trailing)
        }
    }
}

fn request_entry_len(item: &Item) -> usize {
    1 + item.key.len()
        + varint_len(item.cost)
        + varint_len(item.rate.tokens)
        + varint_len(item.rate.period_ns)
        + varint_len(item.rate.burst)
}

fn put_request_entry(out: &mut Vec<u8>, item: &Item) {
    out.push(item.key.len() as u8);
    out.extend_from_slice(&item.key);
    put_varint(out, item.cost);
    put_varint(out, item.rate.tokens);
    put_varint(out, item.rate.period_ns);
    put_varint(out, item.rate.burst);
}

fn put_reply_entry(out: &mut Vec<u8>, answer: &Answer) {
    match answer {
        Answer::Decided(d) => {
            out.push(if d.allowed {
                STATUS_ALLOWED
            } else {
                STATUS_DENIED
            });
            put_varint(out, d.granted);
            put_varint(out, d.remaining);
            put_varint(out, d.retry_after_ns);
        }
        Answer::Refused(r) => out.push(r.code()),
    }
}

/// Encodes a request frame of `items`, which must number 1 to
/// [`MAX_BATCH`] and have keys of 1 to [`MAX_KEY_LEN`] bytes.
pub fn encode_request(batch: u64, fingerprint: u64, items: &[Item]) -> Vec<u8> {
    encode_items(Kind::Request, batch, fingerprint, items)
}

/// Encodes a charge frame of `items`, as [`encode_request`] does a
/// request: the owner books their costs rather than taking them.
pub fn encode_charge(batch: u64, fingerprint: u64, items: &[Item]) -> Vec<u8> {
    encode_items(Kind::Charge, batch, fingerprint, items)
}

fn encode_items(kind: Kind, batch: u64, fingerprint: u64, items: &[Item]) -> Vec<u8> {
    assert!(!items.is_empty() && items.len() <= MAX_BATCH);
    let len = HEADER_LEN + items.iter().map(request_entry_len).sum::<usize>();
    let mut out = Vec::with_capacity(len);
    put_header(&mut out, kind.code(), batch, fingerprint, items.len());
    for item in items {
        assert!(!item.key.is_empty() && item.key.len() <= MAX_KEY_LEN);
        put_request_entry(&mut out, item);
    }
    out
}

/// Decodes a request or charge frame: its header and its entries,
/// borrowing their keys from `frame`, each with the [`Op`] its frame's
/// kind asks for.
pub fn decode_request(frame: &[u8]) -> Result<(Header, Vec<ItemRef<'_>>), FrameError> {
    let header = read_header(frame)?;
    let op = header.kind.op().ok_or(FrameError::WrongKind)?;
    let mut r = Reader {
        buf: frame,
        pos: HEADER_LEN,
    };
    let mut items = Vec::with_capacity(header.count);
    for _ in 0..header.count {
        let len = r.byte()? as usize;
        if len == 0 {
            return Err(FrameError::Malformed);
        }
        let key = r.bytes(len)?;
        let cost = r.varint()?;
        let tokens = r.varint()?;
        let period_ns = r.varint()?;
        let burst = r.varint()?;
        items.push(ItemRef {
            key,
            cost,
            rate: Rate::new(tokens, period_ns, burst),
            op,
        });
    }
    r.finish()?;
    Ok((header, items))
}

/// Encodes a reply frame of `answers`, which must number 1 to
/// [`MAX_BATCH`].
pub fn encode_reply(batch: u64, fingerprint: u64, answers: &[Answer]) -> Vec<u8> {
    assert!(!answers.is_empty() && answers.len() <= MAX_BATCH);
    let mut out = Vec::with_capacity(HEADER_LEN + answers.len() * MAX_REPLY_ENTRY);
    put_header(&mut out, KIND_REPLY, batch, fingerprint, answers.len());
    for a in answers {
        put_reply_entry(&mut out, a);
    }
    out
}

/// Decodes a reply frame.
pub fn decode_reply(frame: &[u8]) -> Result<(Header, Vec<Answer>), FrameError> {
    let header = read_header(frame)?;
    if header.kind != Kind::Reply {
        return Err(FrameError::WrongKind);
    }
    let mut r = Reader {
        buf: frame,
        pos: HEADER_LEN,
    };
    let mut answers = Vec::with_capacity(header.count);
    for _ in 0..header.count {
        let status = r.byte()?;
        let answer = match status {
            STATUS_ALLOWED | STATUS_DENIED => Answer::Decided(Decision {
                allowed: status == STATUS_ALLOWED,
                granted: r.varint()?,
                remaining: r.varint()?,
                retry_after_ns: r.varint()?,
            }),
            code => Answer::Refused(Refusal::from_code(code).ok_or(FrameError::Malformed)?),
        };
        answers.push(answer);
    }
    r.finish()?;
    Ok((header, answers))
}

// ---------------------------------------------------------------------------
// The sender

/// How a [`Forwarder`] batches, retries and caps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForwardConfig {
    /// Most decisions in one frame, 1 to [`MAX_BATCH`].
    pub max_batch: usize,
    /// Largest frame, [`MIN_DATAGRAM`] to [`MAX_DATAGRAM`] bytes. A full
    /// batch of 256 decisions with 16-byte keys and second-scale rates
    /// takes about 7.7 KB; frames over the path's MTU are fragmented by IP,
    /// which a local network carries well and a lossy one does not.
    pub max_datagram: usize,
    /// How long to wait for a reply before the first retry. Each retry
    /// waits twice as long as the one before.
    pub attempt_timeout: Duration,
    /// Retries before a batch's decisions time out.
    pub retries: u32,
    /// Most decisions queued or awaiting a reply for one peer.
    pub max_in_flight_per_peer: usize,
    /// Most decisions queued or awaiting a reply for all peers together.
    pub max_in_flight: usize,
}

impl Default for ForwardConfig {
    fn default() -> Self {
        ForwardConfig {
            max_batch: MAX_BATCH,
            max_datagram: 16 * 1024,
            attempt_timeout: Duration::from_millis(20),
            retries: 2,
            max_in_flight_per_peer: 4096,
            max_in_flight: 65_536,
        }
    }
}

impl ForwardConfig {
    /// Checks every field is in range.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.max_batch == 0 || self.max_batch > MAX_BATCH {
            return Err(ConfigError::MaxBatch(self.max_batch));
        }
        if !(MIN_DATAGRAM..=MAX_DATAGRAM).contains(&self.max_datagram) {
            return Err(ConfigError::MaxDatagram(self.max_datagram));
        }
        if self.attempt_timeout.is_zero() {
            return Err(ConfigError::AttemptTimeout);
        }
        if self.retries > 16 {
            return Err(ConfigError::Retries(self.retries));
        }
        if self.max_in_flight_per_peer == 0 || self.max_in_flight == 0 {
            return Err(ConfigError::InFlight);
        }
        Ok(())
    }

    /// The longest a batch can wait for its reply before it times out: the
    /// first attempt and every retry, each twice as long as the one before.
    pub fn give_up_after(&self) -> Duration {
        self.attempt_timeout
            .saturating_mul((1u32 << (self.retries + 1).min(31)).saturating_sub(1))
    }
}

/// A configuration out of range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConfigError {
    MaxBatch(usize),
    MaxDatagram(usize),
    AttemptTimeout,
    Retries(u32),
    InFlight,
    CacheTtl,
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::MaxBatch(n) => {
                write!(f, "max_batch is {n}; it must be between 1 and {MAX_BATCH}")
            }
            ConfigError::MaxDatagram(n) => write!(
                f,
                "max_datagram is {n}; it must be between {MIN_DATAGRAM} and {MAX_DATAGRAM}"
            ),
            ConfigError::AttemptTimeout => f.write_str("attempt_timeout must be above zero"),
            ConfigError::Retries(n) => write!(f, "retries is {n}; the most is 16"),
            ConfigError::InFlight => f.write_str("the in-flight caps must be above zero"),
            ConfigError::CacheTtl => f.write_str("the reply cache's ttl must be above zero"),
        }
    }
}

impl std::error::Error for ConfigError {}

/// Identifies a submitted decision until it completes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Ticket(pub u64);

/// Why a decision was not queued. The caller decides it locally instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubmitError {
    /// The key is empty or longer than [`MAX_KEY_LEN`].
    InvalidKey,
    /// The peer has [`ForwardConfig::max_in_flight_per_peer`] decisions
    /// queued or awaiting a reply.
    PeerFull,
    /// All peers together have [`ForwardConfig::max_in_flight`].
    Full,
}

impl fmt::Display for SubmitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SubmitError::InvalidKey => "key empty or too long to forward",
            SubmitError::PeerFull => "too many decisions in flight to this peer",
            SubmitError::Full => "too many decisions in flight",
        })
    }
}

impl std::error::Error for SubmitError {}

/// How a forwarded decision ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The owner answered.
    Answered(Answer),
    /// No reply after every retry.
    TimedOut,
}

/// A forwarded decision that ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Completion {
    pub ticket: Ticket,
    pub outcome: Outcome,
}

/// A frame to send.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transmit {
    pub to: SocketAddr,
    pub frame: Vec<u8>,
}

/// What a [`Forwarder`] has done, since it was made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ForwardStats {
    /// Decisions accepted by [`Forwarder::submit`].
    pub submitted: u64,
    /// Decisions refused by a cap.
    pub refused: u64,
    /// Frames sent for the first time.
    pub batches: u64,
    /// Frames sent again.
    pub retransmits: u64,
    /// Decisions answered.
    pub answered: u64,
    /// Decisions that timed out.
    pub timed_out: u64,
    /// Reply frames dropped: malformed, from the wrong peer, or late.
    pub bad_replies: u64,
}

/// Items waiting for the next flush, with their tickets.
type Queue = Vec<(Ticket, Item)>;

#[derive(Debug, Default)]
struct Peer {
    queue: Queue,
    /// Charges, which go in frames of their own.
    charges: Queue,
    /// Queued and awaiting a reply.
    in_flight: usize,
    /// The ring fingerprint of the peer's last reply.
    fingerprint: Option<u64>,
}

#[derive(Debug)]
struct Batch {
    to: SocketAddr,
    tickets: Vec<Ticket>,
    frame: Vec<u8>,
    /// Sends so far.
    sends: u32,
    deadline: u64,
}

/// The sending side of forwarding, as a state machine over a clock in
/// microseconds: queue decisions with [`Forwarder::submit`], send what
/// [`Forwarder::flush`] and [`Forwarder::poll`] return, and hand replies
/// to [`Forwarder::receive`].
#[derive(Debug)]
pub struct Forwarder {
    cfg: ForwardConfig,
    attempt_us: u64,
    fingerprint: u64,
    next_batch: u64,
    next_ticket: u64,
    peers: HashMap<SocketAddr, Peer>,
    in_flight: usize,
    batches: HashMap<u64, Batch>,
    deadlines: BTreeSet<(u64, u64)>,
    stats: ForwardStats,
}

impl Forwarder {
    /// A forwarder with `cfg`. `first_batch` is the first batch id it uses;
    /// pick it at random, so a restarted node's ids do not collide with
    /// replies the owner still caches for its previous run.
    pub fn new(cfg: ForwardConfig, first_batch: u64) -> Result<Forwarder, ConfigError> {
        cfg.validate()?;
        let attempt_us = u64::try_from(cfg.attempt_timeout.as_micros())
            .unwrap_or(u64::MAX)
            .max(1);
        Ok(Forwarder {
            cfg,
            attempt_us,
            fingerprint: 0,
            next_batch: first_batch,
            next_ticket: 0,
            peers: HashMap::new(),
            in_flight: 0,
            batches: HashMap::new(),
            deadlines: BTreeSet::new(),
            stats: ForwardStats::default(),
        })
    }

    /// The configuration.
    pub fn config(&self) -> &ForwardConfig {
        &self.cfg
    }

    /// Sets the ring fingerprint sent with every batch from now on.
    pub fn set_fingerprint(&mut self, fingerprint: u64) {
        self.fingerprint = fingerprint;
    }

    /// The ring fingerprint `peer` sent with its last reply.
    pub fn peer_fingerprint(&self, peer: SocketAddr) -> Option<u64> {
        self.peers.get(&peer).and_then(|p| p.fingerprint)
    }

    /// Decisions queued or awaiting a reply.
    pub fn in_flight(&self) -> usize {
        self.in_flight
    }

    /// Decisions queued or awaiting a reply from `peer`.
    pub fn in_flight_to(&self, peer: SocketAddr) -> usize {
        self.peers.get(&peer).map_or(0, |p| p.in_flight)
    }

    /// Counters since the forwarder was made.
    pub fn stats(&self) -> ForwardStats {
        self.stats
    }

    /// Queues `item` for `to`. It goes out on the next [`Forwarder::flush`].
    pub fn submit(&mut self, to: SocketAddr, item: Item) -> Result<Ticket, SubmitError> {
        self.enqueue(to, item, Op::Take)
    }

    /// Queues a charge of `item.cost` tokens to `item.key` at `to`: the
    /// owner books them whether its bucket has them or not ([`Op::Charge`]).
    /// Charges share the caps, retries and reply cache of decisions, so a
    /// retried charge is booked once.
    pub fn submit_charge(&mut self, to: SocketAddr, item: Item) -> Result<Ticket, SubmitError> {
        self.enqueue(to, item, Op::Charge)
    }

    fn enqueue(&mut self, to: SocketAddr, item: Item, op: Op) -> Result<Ticket, SubmitError> {
        if item.key.is_empty() || item.key.len() > MAX_KEY_LEN {
            return Err(SubmitError::InvalidKey);
        }
        if self.in_flight >= self.cfg.max_in_flight {
            self.stats.refused += 1;
            return Err(SubmitError::Full);
        }
        let peer = self.peers.entry(to).or_default();
        if peer.in_flight >= self.cfg.max_in_flight_per_peer {
            self.stats.refused += 1;
            return Err(SubmitError::PeerFull);
        }
        let ticket = Ticket(self.next_ticket);
        self.next_ticket += 1;
        match op {
            Op::Take => peer.queue.push((ticket, item)),
            Op::Charge => peer.charges.push((ticket, item)),
        }
        peer.in_flight += 1;
        self.in_flight += 1;
        self.stats.submitted += 1;
        Ok(ticket)
    }

    /// Cuts every peer's queues into frames of at most
    /// [`ForwardConfig::max_batch`] decisions and
    /// [`ForwardConfig::max_datagram`] bytes, and returns them to send.
    pub fn flush(&mut self, now_us: u64) -> Vec<Transmit> {
        let mut out = Vec::new();
        let queued: Vec<(SocketAddr, Kind, Queue)> = self
            .peers
            .iter_mut()
            .flat_map(|(&to, peer)| {
                [
                    (to, Kind::Request, std::mem::take(&mut peer.queue)),
                    (to, Kind::Charge, std::mem::take(&mut peer.charges)),
                ]
            })
            .filter(|(_, _, q)| !q.is_empty())
            .collect();
        for (to, kind, queue) in queued {
            self.cut(now_us, to, kind, &queue, &mut out);
        }
        out
    }

    fn cut(
        &mut self,
        now_us: u64,
        to: SocketAddr,
        kind: Kind,
        queue: &[(Ticket, Item)],
        out: &mut Vec<Transmit>,
    ) {
        let max_batch = self.cfg.max_batch;
        let max_bytes = self.cfg.max_datagram;
        let deadline = now_us.saturating_add(self.attempt_us);
        let mut start = 0;
        while start < queue.len() {
            let mut bytes = HEADER_LEN;
            let mut end = start;
            while end < queue.len() && end - start < max_batch {
                let len = request_entry_len(&queue[end].1);
                if bytes + len > max_bytes {
                    break;
                }
                bytes += len;
                end += 1;
            }
            let batch = self.next_batch;
            self.next_batch = self.next_batch.wrapping_add(1);
            let mut frame = Vec::with_capacity(bytes);
            put_header(
                &mut frame,
                kind.code(),
                batch,
                self.fingerprint,
                end - start,
            );
            for (_, item) in &queue[start..end] {
                put_request_entry(&mut frame, item);
            }
            out.push(Transmit {
                to,
                frame: frame.clone(),
            });
            self.batches.insert(
                batch,
                Batch {
                    to,
                    tickets: queue[start..end].iter().map(|(t, _)| *t).collect(),
                    frame,
                    sends: 1,
                    deadline,
                },
            );
            self.deadlines.insert((deadline, batch));
            self.stats.batches += 1;
            start = end;
        }
    }

    /// When [`Forwarder::poll`] next has something to do.
    pub fn next_deadline(&self) -> Option<u64> {
        self.deadlines.first().map(|&(d, _)| d)
    }

    /// Resends the batches whose reply is overdue and times out those with
    /// no retries left.
    pub fn poll(&mut self, now_us: u64) -> (Vec<Transmit>, Vec<Completion>) {
        let mut resend = Vec::new();
        let mut done = Vec::new();
        while let Some(&(deadline, id)) = self.deadlines.first() {
            if deadline > now_us {
                break;
            }
            self.deadlines.pop_first();
            let Some(batch) = self.batches.get_mut(&id) else {
                continue;
            };
            if batch.sends <= self.cfg.retries {
                let wait = self.attempt_us.saturating_mul(1 << batch.sends.min(31));
                batch.sends += 1;
                batch.deadline = now_us.saturating_add(wait);
                self.deadlines.insert((batch.deadline, id));
                resend.push(Transmit {
                    to: batch.to,
                    frame: batch.frame.clone(),
                });
                self.stats.retransmits += 1;
            } else {
                let batch = self.batches.remove(&id).expect("batch present");
                self.release(batch.to, batch.tickets.len());
                self.stats.timed_out += batch.tickets.len() as u64;
                done.extend(batch.tickets.into_iter().map(|ticket| Completion {
                    ticket,
                    outcome: Outcome::TimedOut,
                }));
            }
        }
        (resend, done)
    }

    /// Takes a reply frame from `from`, completing its batch's decisions.
    pub fn receive(
        &mut self,
        from: SocketAddr,
        frame: &[u8],
    ) -> Result<Vec<Completion>, FrameError> {
        let result = self.accept(from, frame);
        if result.is_err() {
            self.stats.bad_replies += 1;
        }
        result
    }

    fn accept(&mut self, from: SocketAddr, frame: &[u8]) -> Result<Vec<Completion>, FrameError> {
        let (header, answers) = decode_reply(frame)?;
        let batch = self.batches.get(&header.batch).ok_or(FrameError::Unknown)?;
        if batch.to != from {
            return Err(FrameError::WrongPeer);
        }
        if batch.tickets.len() != answers.len() {
            return Err(FrameError::CountMismatch);
        }
        let batch = self.batches.remove(&header.batch).expect("batch present");
        self.deadlines.remove(&(batch.deadline, header.batch));
        if let Some(peer) = self.peers.get_mut(&from) {
            peer.fingerprint = Some(header.fingerprint);
        }
        self.release(batch.to, batch.tickets.len());
        self.stats.answered += answers.len() as u64;
        Ok(batch
            .tickets
            .into_iter()
            .zip(answers)
            .map(|(ticket, answer)| Completion {
                ticket,
                outcome: Outcome::Answered(answer),
            })
            .collect())
    }

    fn release(&mut self, to: SocketAddr, n: usize) {
        self.in_flight -= n;
        if let Some(peer) = self.peers.get_mut(&to) {
            peer.in_flight -= n;
            // A peer with nothing in flight keeps no memory but its
            // fingerprint; forget it entirely once that is unknown.
            if peer.in_flight == 0 && peer.fingerprint.is_none() {
                self.peers.remove(&to);
            }
        }
    }

    /// Forgets `peer`'s fingerprint, and the peer itself once nothing is in
    /// flight to it: call when it leaves the cluster.
    pub fn forget(&mut self, peer: SocketAddr) {
        if let Some(p) = self.peers.get_mut(&peer) {
            p.fingerprint = None;
            if p.in_flight == 0 {
                self.peers.remove(&peer);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The owner

/// How a [`Responder`] remembers the replies it sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResponderConfig {
    /// How long a reply is kept to answer retries of its batch: at least
    /// the senders' [`ForwardConfig::give_up_after`].
    pub cache_ttl: Duration,
    /// Most bytes of replies kept. When full the oldest go first, and a
    /// retry of a batch whose reply was dropped is decided again.
    pub max_cache_bytes: usize,
}

impl Default for ResponderConfig {
    fn default() -> Self {
        ResponderConfig {
            cache_ttl: Duration::from_millis(500),
            max_cache_bytes: 4 << 20,
        }
    }
}

/// What a [`Responder`] has done, since it was made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResponderStats {
    /// Batches decided.
    pub batches: u64,
    /// Decisions made.
    pub decisions: u64,
    /// Batches answered again from the cache.
    pub replayed: u64,
    /// Request frames that did not parse.
    pub malformed: u64,
    /// Replies dropped from the cache before their time to make room.
    pub evicted: u64,
}

#[derive(Debug)]
struct Cached {
    expires: u64,
    reply: Arc<[u8]>,
}

/// The owner's side of forwarding: decides each batch once and answers
/// its retries from a cache.
#[derive(Debug)]
pub struct Responder {
    ttl_us: u64,
    max_bytes: usize,
    fingerprint: u64,
    cache: HashMap<(SocketAddr, u64), Cached>,
    /// Cache entries oldest first, with when each expires.
    order: VecDeque<(u64, SocketAddr, u64)>,
    bytes: usize,
    stats: ResponderStats,
}

impl Responder {
    pub fn new(cfg: ResponderConfig) -> Result<Responder, ConfigError> {
        if cfg.cache_ttl.is_zero() {
            return Err(ConfigError::CacheTtl);
        }
        Ok(Responder {
            ttl_us: u64::try_from(cfg.cache_ttl.as_micros()).unwrap_or(u64::MAX),
            max_bytes: cfg.max_cache_bytes,
            fingerprint: 0,
            cache: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            stats: ResponderStats::default(),
        })
    }

    /// Sets the ring fingerprint sent with every reply from now on.
    pub fn set_fingerprint(&mut self, fingerprint: u64) {
        self.fingerprint = fingerprint;
    }

    /// Counters since the responder was made.
    pub fn stats(&self) -> ResponderStats {
        self.stats
    }

    /// Replies kept, and their bytes.
    pub fn cached(&self) -> (usize, usize) {
        (self.cache.len(), self.bytes)
    }

    /// Answers a request frame from `from`, deciding each entry with
    /// `decide` unless the batch was answered before, and returns the
    /// reply frame to send back.
    pub fn handle<F>(
        &mut self,
        now_us: u64,
        from: SocketAddr,
        frame: &[u8],
        mut decide: F,
    ) -> Result<Arc<[u8]>, FrameError>
    where
        F: FnMut(&ItemRef<'_>) -> Answer,
    {
        self.expire(now_us);
        let (header, items) = match decode_request(frame) {
            Ok(r) => r,
            Err(e) => {
                self.stats.malformed += 1;
                return Err(e);
            }
        };
        if let Some(hit) = self.cache.get(&(from, header.batch)) {
            self.stats.replayed += 1;
            return Ok(hit.reply.clone());
        }
        let answers: Vec<Answer> = items.iter().map(&mut decide).collect();
        let reply: Arc<[u8]> = encode_reply(header.batch, self.fingerprint, &answers).into();
        self.stats.batches += 1;
        self.stats.decisions += answers.len() as u64;
        self.remember(now_us, from, header.batch, reply.clone());
        Ok(reply)
    }

    fn remember(&mut self, now_us: u64, from: SocketAddr, batch: u64, reply: Arc<[u8]>) {
        if reply.len() > self.max_bytes {
            return;
        }
        while self.bytes + reply.len() > self.max_bytes {
            let Some((_, f, b)) = self.order.pop_front() else {
                break;
            };
            if let Some(old) = self.cache.remove(&(f, b)) {
                self.bytes -= old.reply.len();
                self.stats.evicted += 1;
            }
        }
        let expires = now_us.saturating_add(self.ttl_us);
        self.bytes += reply.len();
        self.order.push_back((expires, from, batch));
        self.cache.insert((from, batch), Cached { expires, reply });
    }

    fn expire(&mut self, now_us: u64) {
        while let Some(&(expires, from, batch)) = self.order.front() {
            if expires > now_us {
                break;
            }
            self.order.pop_front();
            // The entry this one recorded, not a later one for the same
            // batch.
            if self
                .cache
                .get(&(from, batch))
                .is_some_and(|c| c.expires == expires)
            {
                let c = self.cache.remove(&(from, batch)).expect("entry present");
                self.bytes -= c.reply.len();
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Deciding on the owner

/// The owner's limiter for forwarded decisions: one keyed [`Table`] per
/// distinct rate, made the first time the rate is seen. Keys longer than
/// the table's 32 bytes are kept as a 32-byte digest: their first 16 bytes
/// and a 128-bit keyed hash of the whole key.
///
/// While some of the cluster's members are cut off, an owner decides at
/// its side's share of each rate ([`RateTables::set_share`]): the tables
/// stay those of the whole rates, so a key keeps its state, and run at
/// the share until it is set back.
pub struct RateTables {
    tables: RwLock<HashMap<Rate, Arc<Table>>>,
    /// The share every table runs at, as a fraction; changed only under
    /// the tables' write lock.
    share: RwLock<(usize, usize)>,
    max_rates: usize,
    entries_per_rate: u32,
    digest_key: [[u8; KEY_LEN]; 2],
}

impl fmt::Debug for RateTables {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RateTables")
            .field("rates", &self.rates())
            .field("max_rates", &self.max_rates)
            .field("entries_per_rate", &self.entries_per_rate)
            .finish_non_exhaustive()
    }
}

impl RateTables {
    /// Tables for up to `max_rates` distinct rates, each holding up to
    /// `entries_per_rate` keys (1 to [`crate::table::MAX_ENTRIES`]). Each
    /// table's memory is allocated when its rate is first seen.
    pub fn new(max_rates: usize, entries_per_rate: u32) -> RateTables {
        RateTables {
            tables: RwLock::new(HashMap::new()),
            share: RwLock::new((1, 1)),
            max_rates,
            entries_per_rate: entries_per_rate.clamp(1, crate::table::MAX_ENTRIES),
            digest_key: [crate::siphash::random_key(), crate::siphash::random_key()],
        }
    }

    /// Runs every table, and those made from now on, at `num / den` of
    /// its rate ([`super::fallback::share`]), keeping each key's debt as
    /// time; `1, 1` (or any `num >= den`) is the whole rate. Charges are
    /// booked at the share too, as tokens.
    pub fn set_share(&self, num: usize, den: usize) {
        let tables = self.tables.write().unwrap_or_else(|e| e.into_inner());
        let mut share = self.share.write().unwrap_or_else(|e| e.into_inner());
        if *share == (num, den) {
            return;
        }
        *share = (num, den);
        for (rate, table) in tables.iter() {
            // A share no table can hold (a burst rounded to one token of a
            // period too long) leaves the table at its last rate.
            let _ = table.reconfigure(&super::fallback::share(*rate, num, den));
        }
    }

    /// The share set by [`RateTables::set_share`].
    pub fn share(&self) -> (usize, usize) {
        *self.share.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Distinct rates seen.
    pub fn rates(&self) -> usize {
        self.tables.read().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// Decides `item` at `now_ns`: takes its cost, or books it for a
    /// charge ([`Op::Charge`]).
    pub fn decide(&self, item: &ItemRef<'_>, now_ns: u64) -> Answer {
        let table = match self.table(item.rate) {
            Ok(t) => t,
            Err(r) => return Answer::Refused(r),
        };
        let mut digest = [0u8; KEY_MAX];
        let key = if item.key.len() > KEY_MAX {
            digest[..16].copy_from_slice(&item.key[..16]);
            digest[16..24].copy_from_slice(&siphash13(&self.digest_key[0], item.key).to_le_bytes());
            digest[24..].copy_from_slice(&siphash13(&self.digest_key[1], item.key).to_le_bytes());
            &digest[..]
        } else {
            item.key
        };
        let decided = match item.op {
            Op::Take => table.take(key, now_ns, item.cost),
            Op::Charge => table.book(key, now_ns, item.cost),
        };
        match decided {
            Ok(d) => Answer::Decided(d),
            Err(e) => Answer::Refused(e.into()),
        }
    }

    fn table(&self, rate: Rate) -> Result<Arc<Table>, Refusal> {
        if let Some(t) = self
            .tables
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&rate)
        {
            return Ok(t.clone());
        }
        let mut tables = self.tables.write().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = tables.get(&rate) {
            return Ok(t.clone());
        }
        if tables.len() >= self.max_rates {
            return Err(Refusal::TooManyRates);
        }
        rate.ticks().map_err(|_| Refusal::InvalidRate)?;
        let (num, den) = self.share();
        let table = Arc::new(
            Table::new(&TableConfig::new(
                self.entries_per_rate,
                super::fallback::share(rate, num, den),
            ))
            .map_err(|_| Refusal::InvalidRate)?,
        );
        tables.insert(rate, table.clone());
        Ok(table)
    }
}

// ---------------------------------------------------------------------------
// The tokio driver

#[cfg(feature = "cluster")]
pub use driver::{ForwardError, Forwarding, Plaintext, Seal, spawn};

#[cfg(feature = "cluster")]
mod driver {
    use std::collections::HashMap;
    use std::net::SocketAddr;
    use std::sync::Arc;

    use tokio::net::UdpSocket;
    use tokio::sync::{mpsc, oneshot};
    use tokio::task::JoinHandle;
    use tokio::time::Instant;

    use super::*;

    /// Seals frames on their way out and opens them on their way in. The
    /// cluster's authenticated encryption ([`super::super::wire::Sealer`])
    /// implements it; a datagram that does not open is dropped unparsed.
    pub trait Seal: Send + Sync + 'static {
        /// The datagram that carries `frame` to `to`, or `None` if it
        /// cannot be sealed, in which case the frame is not sent.
        fn seal(&self, to: SocketAddr, frame: &[u8]) -> Option<Vec<u8>>;
        /// The frame `datagram` from `from` carries, or `None` if it is
        /// not genuine.
        fn open(&self, from: SocketAddr, datagram: &[u8]) -> Option<Vec<u8>>;
        /// How many bytes sealing adds to a frame at most.
        fn overhead(&self) -> usize {
            0
        }
    }

    /// Frames as they are, for a network where nobody else can send to the
    /// forwarding port, and for tests.
    #[derive(Debug, Clone, Copy, Default)]
    pub struct Plaintext;

    impl Seal for Plaintext {
        fn seal(&self, _to: SocketAddr, frame: &[u8]) -> Option<Vec<u8>> {
            Some(frame.to_vec())
        }

        fn open(&self, _from: SocketAddr, datagram: &[u8]) -> Option<Vec<u8>> {
            Some(datagram.to_vec())
        }
    }

    /// Why [`Forwarding::decide`] has no answer from the owner. The
    /// caller decides locally.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ForwardError {
        /// Refused before it was sent.
        Refused(SubmitError),
        /// No reply after every retry.
        TimedOut,
        /// The driver has stopped.
        Stopped,
    }

    impl fmt::Display for ForwardError {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            match self {
                ForwardError::Refused(e) => write!(f, "not forwarded: {e}"),
                ForwardError::TimedOut => f.write_str("no reply from the owner"),
                ForwardError::Stopped => f.write_str("forwarding has stopped"),
            }
        }
    }

    impl std::error::Error for ForwardError {}

    type Reply = oneshot::Sender<Result<Answer, ForwardError>>;

    enum Cmd {
        Decide(SocketAddr, Item, Reply),
        Charge(SocketAddr, Item, Reply),
        Fingerprint(u64),
        Stats(oneshot::Sender<(ForwardStats, ResponderStats)>),
        Stop,
    }

    /// A running forwarder and responder on one UDP socket.
    pub struct Forwarding {
        tx: mpsc::Sender<Cmd>,
        local: SocketAddr,
        task: std::sync::Mutex<Option<JoinHandle<()>>>,
    }

    impl fmt::Debug for Forwarding {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("Forwarding")
                .field("local", &self.local)
                .finish_non_exhaustive()
        }
    }

    /// Drives a [`Forwarder`] and a [`Responder`] on `socket`: decisions
    /// for other owners go out in batches, and batches from other nodes
    /// are answered with `decide`. Every datagram passes through `seal`.
    /// Fails with [`std::io::ErrorKind::InvalidInput`] when a
    /// configuration is out of range, or when a frame of
    /// [`ForwardConfig::max_datagram`] bytes would no longer fit a UDP
    /// datagram once sealed.
    pub fn spawn<D>(
        socket: UdpSocket,
        forward: ForwardConfig,
        respond: ResponderConfig,
        seal: Arc<dyn Seal>,
        decide: D,
    ) -> std::io::Result<Forwarding>
    where
        D: Fn(&ItemRef<'_>) -> Answer + Send + 'static,
    {
        let queue = forward.max_in_flight;
        let first = u64::from_le_bytes(crate::siphash::random_key()[..8].try_into().unwrap());
        let invalid = |e: ConfigError| std::io::Error::new(std::io::ErrorKind::InvalidInput, e);
        if forward.max_datagram.saturating_add(seal.overhead()) > MAX_DATAGRAM {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                format!(
                    "max_datagram is {}; sealing adds {} bytes, so it must be at most {}",
                    forward.max_datagram,
                    seal.overhead(),
                    MAX_DATAGRAM.saturating_sub(seal.overhead())
                ),
            ));
        }
        let mut fwd = Forwarder::new(forward, first).map_err(invalid)?;
        let mut resp = Responder::new(respond).map_err(invalid)?;
        let local = socket.local_addr()?;
        let (tx, mut rx) = mpsc::channel::<Cmd>(queue);
        let task = tokio::spawn(async move {
            let start = Instant::now();
            let now = || u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX);
            let mut waiting: HashMap<Ticket, Reply> = HashMap::new();
            // Room for the largest UDP payload over IPv6 too, so no
            // datagram is cut short.
            let mut buf = vec![0u8; u16::MAX as usize];
            let mut out: Vec<Transmit> = Vec::new();
            'run: loop {
                let deadline = fwd
                    .next_deadline()
                    .map(|us| start + Duration::from_micros(us));
                tokio::select! {
                    biased;
                    cmd = rx.recv() => {
                        let Some(cmd) = cmd else { break };
                        if !command(&mut fwd, &mut resp, &mut waiting, cmd) {
                            break;
                        }
                        // Everything queued now goes in this flush.
                        while let Ok(cmd) = rx.try_recv() {
                            if !command(&mut fwd, &mut resp, &mut waiting, cmd) {
                                break 'run;
                            }
                        }
                    }
                    got = socket.recv_from(&mut buf) => {
                        if let Ok((n, from)) = got {
                            datagram(&mut fwd, &mut resp, &mut waiting, &decide, &*seal, now(), from, &buf[..n], &mut out);
                        }
                        // Take what else has arrived without waiting.
                        for _ in 0..64 {
                            match socket.try_recv_from(&mut buf) {
                                Ok((n, from)) => datagram(&mut fwd, &mut resp, &mut waiting, &decide, &*seal, now(), from, &buf[..n], &mut out),
                                Err(_) => break,
                            }
                        }
                    }
                    _ = sleep_until(deadline) => {}
                }
                let t = now();
                let (resend, done) = fwd.poll(t);
                out.extend(resend);
                complete(&mut waiting, done);
                out.extend(fwd.flush(t));
                for o in out.drain(..) {
                    match seal.seal(o.to, &o.frame) {
                        Some(datagram) => {
                            let _ = socket.send_to(&datagram, o.to).await;
                        }
                        None => tracing::warn!(to = %o.to, "forwarding frame could not be sealed"),
                    }
                }
            }
            for (_, reply) in waiting.drain() {
                let _ = reply.send(Err(ForwardError::Stopped));
            }
        });
        Ok(Forwarding {
            tx,
            local,
            task: std::sync::Mutex::new(Some(task)),
        })
    }

    async fn sleep_until(deadline: Option<Instant>) {
        match deadline {
            Some(d) => tokio::time::sleep_until(d).await,
            None => std::future::pending().await,
        }
    }

    fn command(
        fwd: &mut Forwarder,
        resp: &mut Responder,
        waiting: &mut HashMap<Ticket, Reply>,
        cmd: Cmd,
    ) -> bool {
        match cmd {
            Cmd::Decide(to, item, reply) => queued(waiting, fwd.submit(to, item), reply),
            Cmd::Charge(to, item, reply) => queued(waiting, fwd.submit_charge(to, item), reply),
            Cmd::Fingerprint(f) => {
                fwd.set_fingerprint(f);
                resp.set_fingerprint(f);
            }
            Cmd::Stats(reply) => {
                let _ = reply.send((fwd.stats(), resp.stats()));
            }
            Cmd::Stop => return false,
        }
        true
    }

    fn queued(
        waiting: &mut HashMap<Ticket, Reply>,
        submitted: Result<Ticket, SubmitError>,
        reply: Reply,
    ) {
        match submitted {
            Ok(ticket) => {
                waiting.insert(ticket, reply);
            }
            Err(e) => {
                let _ = reply.send(Err(ForwardError::Refused(e)));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn datagram<D>(
        fwd: &mut Forwarder,
        resp: &mut Responder,
        waiting: &mut HashMap<Ticket, Reply>,
        decide: &D,
        seal: &dyn Seal,
        now_us: u64,
        from: SocketAddr,
        bytes: &[u8],
        out: &mut Vec<Transmit>,
    ) where
        D: Fn(&ItemRef<'_>) -> Answer,
    {
        let Some(frame) = seal.open(from, bytes) else {
            tracing::debug!(%from, "forwarding datagram did not open");
            return;
        };
        match read_header(&frame).map(|h| h.kind) {
            Ok(Kind::Request | Kind::Charge) => match resp.handle(now_us, from, &frame, decide) {
                Ok(reply) => out.push(Transmit {
                    to: from,
                    frame: reply.to_vec(),
                }),
                Err(why) => tracing::debug!(%from, %why, "forwarded batch refused"),
            },
            Ok(Kind::Reply) => match fwd.receive(from, &frame) {
                Ok(done) => complete(waiting, done),
                Err(why) => tracing::debug!(%from, %why, "forwarding reply dropped"),
            },
            Err(why) => tracing::debug!(%from, %why, "forwarding frame refused"),
        }
    }

    fn complete(waiting: &mut HashMap<Ticket, Reply>, done: Vec<Completion>) {
        for c in done {
            if let Some(reply) = waiting.remove(&c.ticket) {
                let _ = reply.send(match c.outcome {
                    Outcome::Answered(a) => Ok(a),
                    Outcome::TimedOut => Err(ForwardError::TimedOut),
                });
            }
        }
    }

    impl Forwarding {
        /// The socket's address, which other nodes send batches to.
        pub fn local_addr(&self) -> SocketAddr {
            self.local
        }

        /// Asks the owner at `to` to decide `item`. Never waits for a
        /// queue: over a cap it fails at once with
        /// [`ForwardError::Refused`].
        pub async fn decide(&self, to: SocketAddr, item: Item) -> Result<Answer, ForwardError> {
            self.ask(|reply| Cmd::Decide(to, item, reply)).await
        }

        /// Asks the owner at `to` to book `item.cost` tokens to `item.key`
        /// whether its bucket has them or not ([`Op::Charge`]): how a node
        /// hands over what it granted from its local budget once the owner
        /// is back ([`super::super::fallback`]). Never waits for a queue,
        /// like [`Forwarding::decide`].
        pub async fn charge(&self, to: SocketAddr, item: Item) -> Result<Answer, ForwardError> {
            self.ask(|reply| Cmd::Charge(to, item, reply)).await
        }

        async fn ask(&self, cmd: impl FnOnce(Reply) -> Cmd) -> Result<Answer, ForwardError> {
            let (reply, answer) = oneshot::channel();
            self.tx.try_send(cmd(reply)).map_err(|e| match e {
                mpsc::error::TrySendError::Full(_) => ForwardError::Refused(SubmitError::Full),
                mpsc::error::TrySendError::Closed(_) => ForwardError::Stopped,
            })?;
            answer.await.unwrap_or(Err(ForwardError::Stopped))
        }

        /// Sets the ring fingerprint sent with batches and replies.
        pub async fn set_fingerprint(&self, fingerprint: u64) {
            let _ = self.tx.send(Cmd::Fingerprint(fingerprint)).await;
        }

        /// The forwarder's and the responder's counters.
        pub async fn stats(&self) -> Option<(ForwardStats, ResponderStats)> {
            let (reply, stats) = oneshot::channel();
            self.tx.send(Cmd::Stats(reply)).await.ok()?;
            stats.await.ok()
        }

        /// Stops the driver; decisions still waiting fail with
        /// [`ForwardError::Stopped`].
        pub async fn stop(&self) {
            let _ = self.tx.send(Cmd::Stop).await;
            let task = self.task.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(task) = task {
                let _ = task.await;
            }
        }
    }

    impl Drop for Forwarding {
        fn drop(&mut self) {
            if let Some(task) = self.task.get_mut().unwrap_or_else(|e| e.into_inner()) {
                task.abort();
            }
        }
    }
}

#[cfg(test)]
mod tests;
