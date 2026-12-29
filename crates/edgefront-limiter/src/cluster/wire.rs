//! The cluster's sealed datagrams: authenticated encryption of forwarding
//! frames with ChaCha20-Poly1305, key rotation, and replay windows.
//!
//! [`super::forward`] passes every frame it sends through a [`Seal`] and
//! every datagram it receives back through it; [`Sealer`] is the one the
//! cluster uses. A datagram that does not open, because it was forged,
//! changed, replayed, sent to another node, sealed under a key this node
//! does not hold, or is too old, is dropped before its frame is parsed.
//!
//! # Datagrams
//!
//! A sealed datagram is a 30-byte header, then the frame encrypted with
//! ChaCha20-Poly1305, then its 16-byte tag. Integers are little-endian.
//!
//! | field | size | |
//! |---|---|---|
//! | magic | 1 | `0xEC` |
//! | version | 1 | `1` |
//! | key id | 4 | which cluster key sealed it |
//! | sender | 8 | the sealer's incarnation: random, drawn when it starts |
//! | counter | 8 | the sealer's count of datagrams, never repeated |
//! | sealed at | 8 | when it was sealed, in milliseconds since the Unix epoch |
//!
//! The header is authenticated with the frame, and so is the address the
//! datagram is sent to (its IP as 16 bytes, an IPv4 address mapped into
//! IPv6, then its port), which is not sent: the receiver checks it against
//! its own [`WireConfig::address`], so a datagram captured on its way to
//! one node does not open at another.
//!
//! # Keys
//!
//! Every node holds the same cluster keys, each a 32-byte secret with a
//! 32-bit id ([`Key`]). A datagram is not sealed under the secret itself:
//! the sealer derives a key for itself with HKDF-SHA256 from the secret,
//! its sender id and the key id, and the 96-bit nonce is the counter. The
//! sender id is drawn from the operating system's random source each time
//! a [`Sealer`] is made, so two sealers, or one node before and after a
//! restart, never share a derived key, and the counter never repeats a
//! nonce under one. Receivers keep the keys they derived for each sender,
//! so HKDF runs once per sender and key, not per datagram.
//!
//! Keys rotate without a datagram being refused:
//!
//! 1. add the new key on every node ([`Sealer::add_key`]): it opens
//!    datagrams but seals none;
//! 2. once every node holds it, seal with it on every node
//!    ([`Sealer::use_key`]): datagrams under the old key still open;
//! 3. once every node seals with the new key, remove the old one
//!    ([`Sealer::remove_key`]).
//!
//! A node holds at most [`MAX_KEYS`] keys.
//!
//! # Replays
//!
//! Each sender's datagrams are numbered, so a receiver keeps, for each
//! sender it has heard from, a window over the last [`WINDOW`] counters
//! (RFC 6479's bitmap): a counter it has seen, or one older than the
//! window, is a replay. A counter enters the window only once its datagram
//! has opened, so forged datagrams cannot move it.
//!
//! Windows live in memory, so two more checks cover what they do not:
//!
//! - **Age.** A datagram sealed more than [`WireConfig::max_age`] before
//!   or after the receiver's clock is refused. A sender's window may be
//!   dropped, to make room for a new sender when [`WireConfig::max_senders`]
//!   are tracked, only once its newest datagram is that old, and by then
//!   every datagram it opened is refused by age. If none is that old, the
//!   new sender's datagram is refused instead ([`Rejection::Crowded`]), and
//!   its retry is tried again.
//! - **Restarts.** A receiver refuses datagrams sealed before it started,
//!   so its empty windows after a restart do not let the previous run's
//!   datagrams in again.
//!
//! Both read the wall clock, so nodes' clocks must agree to well within
//! `max_age` (30 seconds by default), as NTP keeps them. A sender whose
//! clock is behind a restarted receiver's has its datagrams refused until
//! its clock passes the receiver's start, and the forwarder retries them
//! or falls back to the local budget meanwhile.

use std::collections::HashMap;
use std::fmt;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ring::aead::{self, Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::hkdf;
use ring::rand::{SecureRandom, SystemRandom};

use crate::clock::Clock;

use super::forward::Seal;

/// Size of a sealed datagram's header.
pub const HEADER_LEN: usize = 30;
/// Size of the Poly1305 tag after the encrypted frame.
pub const TAG_LEN: usize = 16;
/// What sealing adds to a frame.
pub const OVERHEAD: usize = HEADER_LEN + TAG_LEN;
/// Size of a cluster key's secret.
pub const SECRET_LEN: usize = 32;
/// Most keys a node holds at once.
pub const MAX_KEYS: usize = 8;
/// How many counters behind a sender's newest each replay window covers.
pub const WINDOW: u64 = (BLOCKS as u64 - 1) * 64;

const MAGIC: u8 = 0xEC;
const VERSION: u8 = 1;
/// The window's bitmap, in 64-bit blocks (RFC 6479): 1,024 bits, of which
/// the block the newest counter is in may be partly ahead of it.
const BLOCKS: usize = 16;
/// HKDF's salt: the protocol and its version.
const SALT: &[u8] = b"edgefront cluster wire v1";
/// The authenticated destination: an IPv6 address and a port.
const DEST_LEN: usize = 18;

// ---------------------------------------------------------------------------
// Keys

/// A cluster key: a secret every node holds, and the id datagrams name it
/// by.
#[derive(Clone)]
pub struct Key {
    pub id: u32,
    pub secret: [u8; SECRET_LEN],
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Key")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl Key {
    /// A key with a secret from the operating system's random source.
    pub fn generate(id: u32) -> Key {
        let mut secret = [0u8; SECRET_LEN];
        SystemRandom::new()
            .fill(&mut secret)
            .expect("the operating system's random source failed");
        Key { id, secret }
    }

    /// A key from its secret written as 64 hexadecimal digits.
    pub fn from_hex(id: u32, hex: &str) -> Result<Key, KeyError> {
        let hex = hex.trim().as_bytes();
        if hex.len() != 2 * SECRET_LEN {
            return Err(KeyError::BadSecret);
        }
        let digit = |c: u8| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            b'A'..=b'F' => Some(c - b'A' + 10),
            _ => None,
        };
        let mut secret = [0u8; SECRET_LEN];
        for (byte, pair) in secret.iter_mut().zip(hex.as_chunks::<2>().0) {
            *byte = (digit(pair[0]).ok_or(KeyError::BadSecret)? << 4)
                | digit(pair[1]).ok_or(KeyError::BadSecret)?;
        }
        Ok(Key { id, secret })
    }
}

/// Why a key change was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyError {
    /// A key with this id is already held.
    Duplicate(u32),
    /// No key with this id is held.
    Unknown(u32),
    /// The key seals datagrams now, so it cannot be removed.
    InUse(u32),
    /// [`MAX_KEYS`] keys are already held.
    TooMany,
    /// A secret is not 64 hexadecimal digits.
    BadSecret,
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            KeyError::Duplicate(id) => write!(f, "cluster key {id} is already held"),
            KeyError::Unknown(id) => write!(f, "no cluster key {id} is held"),
            KeyError::InUse(id) => write!(f, "cluster key {id} seals datagrams; use another first"),
            KeyError::TooMany => write!(f, "at most {MAX_KEYS} cluster keys may be held"),
            KeyError::BadSecret => f.write_str("a cluster key's secret is 64 hexadecimal digits"),
        }
    }
}

impl std::error::Error for KeyError {}

/// A held key: its id, the HKDF pseudorandom key from its secret, and a
/// serial number no other key held by this sealer ever has, so cached
/// derived keys cannot outlive a key removed and added again.
struct Held {
    id: u32,
    serial: u64,
    prk: hkdf::Prk,
}

struct Keys {
    held: Vec<Held>,
    /// Index into `held` of the key that seals.
    current: usize,
    /// The current key derived for this sealer's own sender id.
    sealing: LessSafeKey,
    next_serial: u64,
}

fn extract(secret: &[u8; SECRET_LEN]) -> hkdf::Prk {
    hkdf::Salt::new(hkdf::HKDF_SHA256, SALT).extract(secret)
}

/// The ChaCha20-Poly1305 key `sender` seals with under the key `id`.
fn derive(prk: &hkdf::Prk, id: u32, sender: u64) -> LessSafeKey {
    let sender = sender.to_le_bytes();
    let id = id.to_le_bytes();
    let info = [&sender[..], &id[..]];
    let okm = prk
        .expand(&info, &CHACHA20_POLY1305)
        .expect("32 bytes is within HKDF-SHA256's output");
    LessSafeKey::new(UnboundKey::from(okm))
}

// ---------------------------------------------------------------------------
// Replay windows

/// The counters of one sender's datagrams opened so far, as RFC 6479's
/// bitmap: block `(c / 64) % BLOCKS` holds counter `c`'s bit.
#[derive(Debug, Clone, Default)]
struct Window {
    /// The newest counter opened, once `any`.
    top: u64,
    any: bool,
    bits: [u64; BLOCKS],
}

impl Window {
    /// Whether `counter` would be new: ahead of the newest, or within
    /// [`WINDOW`] behind it and not yet seen.
    fn fresh(&self, counter: u64) -> bool {
        if !self.any || counter > self.top {
            return true;
        }
        if self.top - counter >= WINDOW {
            return false;
        }
        let block = (counter / 64) as usize % BLOCKS;
        self.bits[block] & (1 << (counter % 64)) == 0
    }

    /// Records `counter`, which [`Window::fresh`] has accepted.
    fn mark(&mut self, counter: u64) {
        if !self.any {
            self.any = true;
            self.top = counter;
        } else if counter > self.top {
            // Clear the blocks the window moves into.
            let from = self.top / 64;
            let to = counter / 64;
            let clear = (to - from).min(BLOCKS as u64);
            for i in 1..=clear {
                self.bits[((from + i) % BLOCKS as u64) as usize] = 0;
            }
            self.top = counter;
        }
        let block = (counter / 64) as usize % BLOCKS;
        self.bits[block] |= 1 << (counter % 64);
    }
}

/// What a receiver keeps about one sender.
struct Peer {
    window: Window,
    /// The newest `sealed at` among its datagrams that opened.
    newest_ms: u64,
    /// Keys derived for this sender, by the held key's serial.
    keys: Vec<(u64, LessSafeKey)>,
}

impl Peer {
    fn key(&self, serial: u64) -> Option<&LessSafeKey> {
        self.keys.iter().find(|(s, _)| *s == serial).map(|(_, k)| k)
    }
}

// ---------------------------------------------------------------------------
// Configuration, clocks and counters

/// How a [`Sealer`] checks the datagrams it opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WireConfig {
    /// The address other nodes send this node's datagrams to: the one its
    /// cluster members know it by. Datagrams sealed for another address do
    /// not open. Its IP must not be unspecified, nor its port 0.
    pub address: SocketAddr,
    /// How far a datagram's sealing time may be from this node's clock,
    /// either way: 1 second to 1 hour.
    pub max_age: Duration,
    /// Most senders whose replay windows are kept, 1 to 65,536.
    pub max_senders: usize,
}

impl WireConfig {
    /// The defaults for a node reached at `address`: datagrams up to 30
    /// seconds old, and windows for up to 1,024 senders.
    pub fn new(address: SocketAddr) -> WireConfig {
        WireConfig {
            address,
            max_age: Duration::from_secs(30),
            max_senders: 1024,
        }
    }

    /// Checks every field is in range.
    pub fn validate(&self) -> Result<(), WireConfigError> {
        if self.address.ip().is_unspecified() || self.address.port() == 0 {
            return Err(WireConfigError::Address(self.address));
        }
        if !(Duration::from_secs(1)..=Duration::from_secs(3600)).contains(&self.max_age) {
            return Err(WireConfigError::MaxAge(self.max_age));
        }
        if !(1..=65_536).contains(&self.max_senders) {
            return Err(WireConfigError::MaxSenders(self.max_senders));
        }
        Ok(())
    }
}

/// A [`WireConfig`] field out of range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WireConfigError {
    Address(SocketAddr),
    MaxAge(Duration),
    MaxSenders(usize),
}

impl fmt::Display for WireConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WireConfigError::Address(a) => write!(
                f,
                "the cluster address is {a}; it must name a host and a port other nodes reach"
            ),
            WireConfigError::MaxAge(d) => {
                write!(f, "max_age is {d:?}; it must be between 1 s and 1 h")
            }
            WireConfigError::MaxSenders(n) => {
                write!(f, "max_senders is {n}; it must be between 1 and 65536")
            }
        }
    }
}

impl std::error::Error for WireConfigError {}

/// The wall clock, in nanoseconds since the Unix epoch: what a [`Sealer`]
/// stamps datagrams with and checks their age against. Unlike
/// [`crate::clock::MonotonicClock`] it can step back when the system time
/// is set; a step back only makes datagrams look newer by as much.
#[derive(Debug, Clone, Copy, Default)]
pub struct UnixClock;

impl Clock for UnixClock {
    fn now_ns(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_nanos()).unwrap_or(u64::MAX))
    }
}

/// Why a datagram did not open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rejection {
    /// Shorter than a header and a tag, or not this format and version.
    Malformed,
    /// Sealed under a key id this node does not hold.
    UnknownKey,
    /// Sealed more than `max_age` before or after this node's clock.
    Stale,
    /// Sealed before this node's sealer started.
    BeforeStart,
    /// A counter this sender has used already, or one older than its
    /// window.
    Replayed,
    /// Did not authenticate: forged, changed, or sealed for another
    /// address.
    Forged,
    /// A new sender, with `max_senders` windows kept and none old enough
    /// to drop.
    Crowded,
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Rejection::Malformed => "not a sealed cluster datagram",
            Rejection::UnknownKey => "sealed under a key this node does not hold",
            Rejection::Stale => "sealed too long before or after this node's clock",
            Rejection::BeforeStart => "sealed before this node started",
            Rejection::Replayed => "a replay",
            Rejection::Forged => "did not authenticate",
            Rejection::Crowded => "too many senders to track another",
        })
    }
}

impl std::error::Error for Rejection {}

/// Why a frame was not sealed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealError {
    /// The sealer has used every counter; a new [`Sealer`] has a new
    /// sender id and starts again.
    Exhausted,
}

impl fmt::Display for SealError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the sealer has used every counter")
    }
}

impl std::error::Error for SealError {}

/// A [`Sealer`]'s counters since it started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WireStats {
    pub sealed: u64,
    pub opened: u64,
    pub malformed: u64,
    pub unknown_key: u64,
    pub stale: u64,
    pub before_start: u64,
    pub replayed: u64,
    pub forged: u64,
    pub crowded: u64,
    /// Senders whose windows are kept now.
    pub senders: u64,
}

#[derive(Default)]
struct Counters {
    sealed: AtomicU64,
    opened: AtomicU64,
    refused: [AtomicU64; 7],
}

fn slot(r: Rejection) -> usize {
    match r {
        Rejection::Malformed => 0,
        Rejection::UnknownKey => 1,
        Rejection::Stale => 2,
        Rejection::BeforeStart => 3,
        Rejection::Replayed => 4,
        Rejection::Forged => 5,
        Rejection::Crowded => 6,
    }
}

// ---------------------------------------------------------------------------
// The sealer

/// Seals this node's frames and opens other nodes' datagrams; see the
/// module documentation. Shared by every task of a node through `&self`.
pub struct Sealer {
    config: WireConfig,
    clock: Arc<dyn Clock>,
    sender: u64,
    /// The next counter to seal with.
    counter: AtomicU64,
    /// When this sealer started, in milliseconds since the Unix epoch.
    started_ms: u64,
    dest: [u8; DEST_LEN],
    keys: RwLock<Keys>,
    peers: Mutex<HashMap<u64, Peer>>,
    counters: Counters,
}

impl fmt::Debug for Sealer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Sealer")
            .field("address", &self.config.address)
            .field("sender", &format_args!("{:016x}", self.sender))
            .field("keys", &self.key_ids())
            .field("current", &self.current_key())
            .finish_non_exhaustive()
    }
}

fn destination(addr: SocketAddr) -> [u8; DEST_LEN] {
    let ip = match addr.ip() {
        IpAddr::V4(v4) => v4.to_ipv6_mapped(),
        IpAddr::V6(v6) => v6,
    };
    let mut out = [0u8; DEST_LEN];
    out[..16].copy_from_slice(&ip.octets());
    out[16..].copy_from_slice(&addr.port().to_be_bytes());
    out
}

fn nonce(counter: u64) -> Nonce {
    let mut n = [0u8; aead::NONCE_LEN];
    n[4..].copy_from_slice(&counter.to_le_bytes());
    Nonce::assume_unique_for_key(n)
}

fn aad(header: &[u8], dest: &[u8; DEST_LEN]) -> [u8; HEADER_LEN + DEST_LEN] {
    let mut a = [0u8; HEADER_LEN + DEST_LEN];
    a[..HEADER_LEN].copy_from_slice(&header[..HEADER_LEN]);
    a[HEADER_LEN..].copy_from_slice(dest);
    a
}

/// A sealed datagram's header fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WireHeader {
    pub key_id: u32,
    pub sender: u64,
    pub counter: u64,
    pub sealed_at_ms: u64,
}

/// Reads a sealed datagram's header, checking its magic, version and that
/// a tag follows. Says nothing about whether it is genuine.
pub fn read_header(datagram: &[u8]) -> Result<WireHeader, Rejection> {
    if datagram.len() < OVERHEAD || datagram[0] != MAGIC || datagram[1] != VERSION {
        return Err(Rejection::Malformed);
    }
    let u64_at = |at: usize| u64::from_le_bytes(datagram[at..at + 8].try_into().unwrap());
    Ok(WireHeader {
        key_id: u32::from_le_bytes(datagram[2..6].try_into().unwrap()),
        sender: u64_at(6),
        counter: u64_at(14),
        sealed_at_ms: u64_at(22),
    })
}

impl Sealer {
    /// A sealer for the node at `config.address`, sealing with `key`, on
    /// the wall clock.
    pub fn new(config: WireConfig, key: Key) -> Result<Sealer, WireConfigError> {
        Sealer::with_clock(config, key, Arc::new(UnixClock))
    }

    /// As [`Sealer::new`], reading the time in nanoseconds since the Unix
    /// epoch from `clock`.
    pub fn with_clock(
        config: WireConfig,
        key: Key,
        clock: Arc<dyn Clock>,
    ) -> Result<Sealer, WireConfigError> {
        let mut sender = [0u8; 8];
        SystemRandom::new()
            .fill(&mut sender)
            .expect("the operating system's random source failed");
        Sealer::with_sender(config, key, clock, u64::from_le_bytes(sender))
    }

    /// As [`Sealer::with_clock`] with a chosen sender id, for tests and
    /// fuzzing: two sealers with the same id and a key in common reuse
    /// nonces, so anything else must take a random one.
    #[doc(hidden)]
    pub fn with_sender(
        config: WireConfig,
        key: Key,
        clock: Arc<dyn Clock>,
        sender: u64,
    ) -> Result<Sealer, WireConfigError> {
        config.validate()?;
        let prk = extract(&key.secret);
        let sealing = derive(&prk, key.id, sender);
        let started_ms = clock.now_ns() / 1_000_000;
        Ok(Sealer {
            dest: destination(config.address),
            config,
            clock,
            sender,
            counter: AtomicU64::new(0),
            started_ms,
            keys: RwLock::new(Keys {
                held: vec![Held {
                    id: key.id,
                    serial: 0,
                    prk,
                }],
                current: 0,
                sealing,
                next_serial: 1,
            }),
            peers: Mutex::new(HashMap::new()),
            counters: Counters::default(),
        })
    }

    /// This sealer's sender id.
    pub fn sender(&self) -> u64 {
        self.sender
    }

    /// The configuration it was made with.
    pub fn config(&self) -> &WireConfig {
        &self.config
    }

    fn keys(&self) -> std::sync::RwLockReadGuard<'_, Keys> {
        self.keys.read().unwrap_or_else(|e| e.into_inner())
    }

    fn keys_mut(&self) -> std::sync::RwLockWriteGuard<'_, Keys> {
        self.keys.write().unwrap_or_else(|e| e.into_inner())
    }

    fn peers(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Peer>> {
        self.peers.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The ids of the keys held, the sealing one among them.
    pub fn key_ids(&self) -> Vec<u32> {
        self.keys().held.iter().map(|k| k.id).collect()
    }

    /// The id of the key that seals.
    pub fn current_key(&self) -> u32 {
        let keys = self.keys();
        keys.held[keys.current].id
    }

    /// Holds `key` too: datagrams sealed under it open, but this node goes
    /// on sealing with its current key (step 1 of a rotation).
    pub fn add_key(&self, key: Key) -> Result<(), KeyError> {
        let mut keys = self.keys_mut();
        if keys.held.iter().any(|k| k.id == key.id) {
            return Err(KeyError::Duplicate(key.id));
        }
        if keys.held.len() >= MAX_KEYS {
            return Err(KeyError::TooMany);
        }
        let serial = keys.next_serial;
        keys.next_serial += 1;
        keys.held.push(Held {
            id: key.id,
            serial,
            prk: extract(&key.secret),
        });
        Ok(())
    }

    /// Seals with the held key `id` from now on (step 2 of a rotation).
    pub fn use_key(&self, id: u32) -> Result<(), KeyError> {
        let mut keys = self.keys_mut();
        let i = keys
            .held
            .iter()
            .position(|k| k.id == id)
            .ok_or(KeyError::Unknown(id))?;
        keys.sealing = derive(&keys.held[i].prk, id, self.sender);
        keys.current = i;
        Ok(())
    }

    /// Stops holding key `id`: datagrams under it no longer open (step 3
    /// of a rotation). The key that seals cannot be removed.
    pub fn remove_key(&self, id: u32) -> Result<(), KeyError> {
        let serial = {
            let mut keys = self.keys_mut();
            let i = keys
                .held
                .iter()
                .position(|k| k.id == id)
                .ok_or(KeyError::Unknown(id))?;
            if i == keys.current {
                return Err(KeyError::InUse(id));
            }
            let serial = keys.held.remove(i).serial;
            if keys.current > i {
                keys.current -= 1;
            }
            serial
        };
        for peer in self.peers().values_mut() {
            peer.keys.retain(|(s, _)| *s != serial);
        }
        Ok(())
    }

    fn now_ms(&self) -> u64 {
        self.clock.now_ns() / 1_000_000
    }

    /// Seals `frame` for the node at `to`.
    pub fn seal_to(&self, to: SocketAddr, frame: &[u8]) -> Result<Vec<u8>, SealError> {
        let mut counter = self.counter.load(Ordering::Relaxed);
        loop {
            let next = counter.checked_add(1).ok_or(SealError::Exhausted)?;
            match self.counter.compare_exchange_weak(
                counter,
                next,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(seen) => counter = seen,
            }
        }
        let keys = self.keys();
        let mut out = Vec::with_capacity(OVERHEAD + frame.len());
        out.push(MAGIC);
        out.push(VERSION);
        out.extend_from_slice(&keys.held[keys.current].id.to_le_bytes());
        out.extend_from_slice(&self.sender.to_le_bytes());
        out.extend_from_slice(&counter.to_le_bytes());
        out.extend_from_slice(&self.now_ms().to_le_bytes());
        out.extend_from_slice(frame);
        let aad = aad(&out, &destination(to));
        let (_, body) = out.split_at_mut(HEADER_LEN);
        let tag = keys
            .sealing
            .seal_in_place_separate_tag(nonce(counter), Aad::from(aad), body)
            .expect("a frame fits ChaCha20-Poly1305's limit");
        out.extend_from_slice(tag.as_ref());
        drop(keys);
        self.counters.sealed.fetch_add(1, Ordering::Relaxed);
        Ok(out)
    }

    /// The frame `datagram` carries, if it is genuine, sealed for this
    /// node, fresh and not seen before.
    pub fn open_datagram(&self, datagram: &[u8]) -> Result<Vec<u8>, Rejection> {
        let opened = self.try_open(datagram);
        match &opened {
            Ok(_) => self.counters.opened.fetch_add(1, Ordering::Relaxed),
            Err(r) => self.counters.refused[slot(*r)].fetch_add(1, Ordering::Relaxed),
        };
        opened
    }

    fn try_open(&self, datagram: &[u8]) -> Result<Vec<u8>, Rejection> {
        let h = read_header(datagram)?;
        let now = self.now_ms();
        let max_age = u64::try_from(self.config.max_age.as_millis()).unwrap_or(u64::MAX);
        if h.sealed_at_ms.abs_diff(now) > max_age {
            return Err(Rejection::Stale);
        }
        if h.sealed_at_ms < self.started_ms {
            return Err(Rejection::BeforeStart);
        }
        let keys = self.keys();
        let held = keys
            .held
            .iter()
            .find(|k| k.id == h.key_id)
            .ok_or(Rejection::UnknownKey)?;
        let mut peers = self.peers();
        // A known sender's window refuses a replay before any decryption.
        let cached = match peers.get(&h.sender) {
            Some(peer) if !peer.window.fresh(h.counter) => return Err(Rejection::Replayed),
            Some(peer) => peer.key(held.serial).cloned(),
            None => None,
        };
        let derived = cached.is_none();
        let key = cached.unwrap_or_else(|| derive(&held.prk, h.key_id, h.sender));
        let serial = held.serial;
        drop(keys);
        let aad = aad(datagram, &self.dest);
        let mut body = datagram[HEADER_LEN..].to_vec();
        let len = key
            .open_in_place(nonce(h.counter), Aad::from(aad), &mut body)
            .map_err(|_| Rejection::Forged)?
            .len();
        body.truncate(len);
        if !peers.contains_key(&h.sender) {
            self.make_room(&mut peers, now, max_age)?;
            peers.insert(
                h.sender,
                Peer {
                    window: Window::default(),
                    newest_ms: 0,
                    keys: Vec::new(),
                },
            );
        }
        let peer = peers.get_mut(&h.sender).expect("inserted above");
        peer.window.mark(h.counter);
        peer.newest_ms = peer.newest_ms.max(h.sealed_at_ms);
        if derived && peer.keys.len() < MAX_KEYS {
            peer.keys.push((serial, key));
        }
        Ok(body)
    }

    /// Makes room for one more sender: drops the window of the sender
    /// heard from longest ago if its newest datagram is older than
    /// `max_age`, so all it ever sent is refused by age from now on.
    fn make_room(
        &self,
        peers: &mut HashMap<u64, Peer>,
        now: u64,
        max_age: u64,
    ) -> Result<(), Rejection> {
        if peers.len() < self.config.max_senders {
            return Ok(());
        }
        let (&oldest, peer) = peers
            .iter()
            .min_by_key(|(_, p)| p.newest_ms)
            .expect("max_senders is at least 1");
        if now.saturating_sub(peer.newest_ms) <= max_age {
            return Err(Rejection::Crowded);
        }
        peers.remove(&oldest);
        Ok(())
    }

    /// Counters since this sealer started.
    pub fn stats(&self) -> WireStats {
        let r = |x: Rejection| self.counters.refused[slot(x)].load(Ordering::Relaxed);
        WireStats {
            sealed: self.counters.sealed.load(Ordering::Relaxed),
            opened: self.counters.opened.load(Ordering::Relaxed),
            malformed: r(Rejection::Malformed),
            unknown_key: r(Rejection::UnknownKey),
            stale: r(Rejection::Stale),
            before_start: r(Rejection::BeforeStart),
            replayed: r(Rejection::Replayed),
            forged: r(Rejection::Forged),
            crowded: r(Rejection::Crowded),
            senders: self.peers().len() as u64,
        }
    }
}

impl Seal for Sealer {
    fn seal(&self, to: SocketAddr, frame: &[u8]) -> Option<Vec<u8>> {
        self.seal_to(to, frame).ok()
    }

    fn open(&self, _from: SocketAddr, datagram: &[u8]) -> Option<Vec<u8>> {
        self.open_datagram(datagram).ok()
    }

    fn overhead(&self) -> usize {
        OVERHEAD
    }
}

#[cfg(test)]
mod tests;
