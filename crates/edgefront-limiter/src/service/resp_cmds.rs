//! The commands of the Redis front end: what a Redis limiter client asks
//! for, answered from an in-process keyspace so no Redis has to run.
//!
//! [`RedisCommands`] is the [`CommandHandler`] that [`resp::serve`](super::resp::serve)
//! hands commands to. It answers:
//!
//! | command | as |
//! |---|---|
//! | `CL.THROTTLE key max_burst count period [quantity]` | redis-cell, below |
//! | `INCR`, `INCRBY`, `DECR`, `DECRBY` | Redis, on 64-bit integers |
//! | `EXPIRE`, `PEXPIRE` (with `NX`, `XX`, `GT`, `LT`), `TTL`, `PTTL`, `PERSIST` | Redis |
//! | `GET`, `MGET`, `SET` (with `NX`, `XX`, `GET`, `EX`, `PX`, `EXAT`, `PXAT`, `KEEPTTL`), `SETEX`, `PSETEX`, `DEL`, `EXISTS` | Redis |
//! | `PING`, `ECHO`, `INFO`, `TIME`, `DBSIZE`, `SELECT 0`, `FLUSHDB`, `FLUSHALL` | Redis |
//! | `CLIENT ID`, `GETNAME`, `SETNAME`, `SETINFO`, `UNWATCH` | Redis |
//!
//! `HELLO`, `AUTH`, `QUIT`, `MULTI`, `EXEC` and `DISCARD` are answered by
//! [`resp::serve`](super::resp::serve) itself. Anything else gets an error and the connection
//! carries on: Redis's `unknown command` error, or for the commands
//! limiter libraries reach for that edgefront does not serve (Lua
//! scripts, `WATCH`, sorted sets, pub/sub) an error naming what to use
//! instead.
//!
//! # CL.THROTTLE
//!
//! `CL.THROTTLE` answers as the redis-cell module does, GCRA with the
//! module's arithmetic, so a client sees the same five integers from
//! edgefront as from Redis with redis-cell:
//!
//! 1. `0` allowed or `1` limited;
//! 2. the limit, `max_burst + 1`;
//! 3. what remains of it;
//! 4. the seconds until a retry can succeed, `-1` when allowed (or when
//!    `quantity` is over the limit and never can);
//! 5. the seconds until the limit is whole again.
//!
//! The emission interval is `period` seconds over `count`, in whole
//! nanoseconds, and the tolerance `max_burst + 1` intervals. The key holds
//! the theoretical arrival time in nanoseconds since the Unix epoch and
//! expires when it passes, as in Redis. `quantity` 0 looks without
//! taking. Remaining is counted in whole microseconds, as redis-cell
//! counts it, and both times are whole seconds rounded up when they have a
//! millisecond part. Where redis-cell would overflow or divide by zero
//! (a negative argument, a rate over a million a second) edgefront
//! answers an error, or counts remaining in nanoseconds, instead.
//!
//! # Windows
//!
//! The keyspace holds strings and 64-bit integers with an optional expiry
//! to the nanosecond, so a fixed window is the usual `INCR key` then
//! `EXPIRE key 60` (when the count is 1, or with `NX`, or in a `MULTI`),
//! or `SET key 0 EX 60 NX` (or `SETEX key 60 0`) then `INCRBY key n`,
//! with Redis's answers, errors and overflow checks. `MGET` reads a
//! sliding window's current and previous counts in one command. An expired key is gone for every command
//! from the nanosecond it expires.
//!
//! # Memory
//!
//! [`Keyspace`] is split into shards, each a hash map under its own lock,
//! so connections on different cores rarely meet. Every key is charged
//! its bytes, its value's and [`ENTRY_OVERHEAD`], and each shard holds
//! its share of [`KeyspaceOptions::max_memory`]. A write that would pass
//! it first drops the shard's expired keys, when one is due, and
//! otherwise is refused with Redis's `OOM` error, as Redis's `noeviction`
//! policy refuses it: keys are never evicted early, which would hand a
//! limited client a fresh window. Commands that do not grow a key
//! (`DEL`, a limited `CL.THROTTLE`, `TTL`) always run. Expired keys are
//! dropped when a command touches them, when their shard is full and by
//! [`Keyspace::sweep`], which a server runs now and then.
//!
//! # Time
//!
//! Expiries and redis-cell's arrival times are wall-clock nanoseconds,
//! read once per command from a [`Clock`]: [`UnixClock`] in a server, the
//! system time when it started moved on by the monotonic clock, so time
//! never goes backwards under the keyspace.

use std::collections::HashMap;
use std::collections::hash_map::RandomState;
use std::fmt::Write as _;
use std::hash::BuildHasher;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use super::resp::{Command, CommandHandler, Encoder, REDIS_VERSION, Session, parse_int};
use crate::clock::Clock;

const NS_PER_MS: u64 = 1_000_000;
const NS_PER_S: u64 = 1_000_000_000;

/// What a key costs besides its bytes and its value's: the map's slot,
/// the entry and the allocation's header, rounded up.
pub const ENTRY_OVERHEAD: usize = 64;

/// The wall clock as nanoseconds since the Unix epoch: the system time
/// when it was made, moved on by the monotonic clock, so it never goes
/// backwards when the system time is stepped.
#[derive(Debug, Clone, Copy)]
pub struct UnixClock {
    start: Instant,
    start_unix_ns: u64,
}

impl UnixClock {
    /// A clock reading the system time now.
    pub fn new() -> UnixClock {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        UnixClock {
            start: Instant::now(),
            start_unix_ns: u64::try_from(since.as_nanos()).unwrap_or(u64::MAX),
        }
    }
}

impl Default for UnixClock {
    fn default() -> UnixClock {
        UnixClock::new()
    }
}

impl Clock for UnixClock {
    fn now_ns(&self) -> u64 {
        let elapsed = u64::try_from(self.start.elapsed().as_nanos()).unwrap_or(u64::MAX);
        self.start_unix_ns.saturating_add(elapsed)
    }
}

/// How big a [`Keyspace`] may grow and how it is split.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyspaceOptions {
    /// The most bytes the keys may be charged, Redis's `maxmemory`.
    pub max_memory: usize,
    /// How many shards, rounded up to a power of two.
    pub shards: usize,
}

impl Default for KeyspaceOptions {
    fn default() -> KeyspaceOptions {
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        KeyspaceOptions {
            max_memory: 256 << 20,
            shards: (cores * 8).clamp(16, 1024),
        }
    }
}

/// A key's value: Redis encodes a string that is a canonical integer as
/// one, and so does this.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Val {
    Int(i64),
    Str(Box<[u8]>),
}

impl Val {
    fn from_bytes(b: &[u8]) -> Val {
        match parse_int(b) {
            Some(n) => Val::Int(n),
            None => Val::Str(b.into()),
        }
    }

    fn int(&self) -> Option<i64> {
        match self {
            Val::Int(n) => Some(*n),
            Val::Str(s) => parse_int(s),
        }
    }

    fn heap(&self) -> usize {
        match self {
            Val::Int(_) => 0,
            Val::Str(s) => s.len(),
        }
    }

    fn write(&self, out: &mut Encoder<'_>) {
        match self {
            Val::Int(n) => {
                let mut b = [0u8; 20];
                out.bulk(format_int(*n, &mut b));
            }
            Val::Str(s) => out.bulk(s),
        }
    }
}

fn format_int(n: i64, buf: &mut [u8; 20]) -> &[u8] {
    let mut i = buf.len();
    let mut m = n.unsigned_abs();
    loop {
        i -= 1;
        buf[i] = b'0' + (m % 10) as u8;
        m /= 10;
        if m == 0 {
            break;
        }
    }
    if n < 0 {
        i -= 1;
        buf[i] = b'-';
    }
    &buf[i..]
}

/// A key's value and when it expires, in Unix nanoseconds (0: never).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    val: Val,
    expires: u64,
}

impl Entry {
    fn live(&self, now: u64) -> bool {
        self.expires == 0 || self.expires > now
    }
}

fn cost(key: &[u8], e: &Entry) -> usize {
    key.len() + e.val.heap() + ENTRY_OVERHEAD
}

#[derive(Debug, Default)]
struct Shard {
    map: HashMap<Box<[u8]>, Entry>,
    used: usize,
    /// No key in the shard expires before this (`u64::MAX`: none does).
    next_expiry: u64,
}

impl Shard {
    /// Drops the expired keys and works out when the next one expires.
    fn sweep(&mut self, now: u64) -> usize {
        let mut next = u64::MAX;
        let mut freed = 0;
        let before = self.map.len();
        self.map.retain(|k, e| {
            if e.live(now) {
                if e.expires != 0 {
                    next = next.min(e.expires);
                }
                true
            } else {
                freed += cost(k, e);
                false
            }
        });
        self.used -= freed;
        self.next_expiry = next;
        before - self.map.len()
    }
}

/// A write refused because the shard is full, Redis's `OOM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OutOfMemory;

/// The keys, in shards under their own locks. See the [module
/// documentation](self#memory).
#[derive(Debug)]
pub struct Keyspace {
    shards: Box<[Mutex<Shard>]>,
    hasher: RandomState,
    budget: usize,
    max_memory: usize,
}

impl Keyspace {
    /// An empty keyspace.
    pub fn new(options: &KeyspaceOptions) -> Keyspace {
        let n = options.shards.clamp(1, 1 << 16).next_power_of_two();
        Keyspace {
            shards: (0..n)
                .map(|_| {
                    Mutex::new(Shard {
                        next_expiry: u64::MAX,
                        ..Shard::default()
                    })
                })
                .collect(),
            hasher: RandomState::new(),
            budget: options.max_memory.div_ceil(n),
            max_memory: options.max_memory,
        }
    }

    fn shard(&self, key: &[u8]) -> MutexGuard<'_, Shard> {
        let h = self.hasher.hash_one(key);
        let i = (h >> 32) as usize & (self.shards.len() - 1);
        lock(&self.shards[i])
    }

    /// Runs `f` on `key`'s live entry, or on `None`, atomically: what `f`
    /// leaves is the key's new state. If that grows the shard past its
    /// share of the memory, the change is refused and the key keeps its
    /// old state.
    fn update<R>(
        &self,
        key: &[u8],
        now: u64,
        f: impl FnOnce(&mut Option<Entry>) -> R,
    ) -> Result<R, OutOfMemory> {
        let mut shard = self.shard(key);
        let shard = &mut *shard;
        let (owned, mut cur) = match shard.map.remove_entry(key) {
            Some((k, e)) if e.live(now) => (Some(k), Some(e)),
            Some((k, e)) => {
                shard.used -= cost(&k, &e);
                (Some(k), None)
            }
            None => (None, None),
        };
        let old = cur.as_ref().map_or(0, |e| cost(key, e));
        let before = cur.clone();
        let r = f(&mut cur);
        let new = cur.as_ref().map_or(0, |e| cost(key, e));
        if new > old && shard.used - old + new > self.budget {
            if now >= shard.next_expiry {
                shard.sweep(now);
            }
            if shard.used - old + new > self.budget {
                if let Some(e) = before {
                    shard.map.insert(owned.unwrap_or_else(|| key.into()), e);
                }
                return Err(OutOfMemory);
            }
        }
        shard.used = shard.used - old + new;
        if let Some(e) = cur {
            if e.expires != 0 {
                shard.next_expiry = shard.next_expiry.min(e.expires);
            }
            shard.map.insert(owned.unwrap_or_else(|| key.into()), e);
        }
        Ok(r)
    }

    /// Reads `key`'s live entry.
    fn read<R>(&self, key: &[u8], now: u64, f: impl FnOnce(Option<&Entry>) -> R) -> R {
        let shard = self.shard(key);
        f(shard.map.get(key).filter(|e| e.live(now)))
    }

    /// Drops every expired key, returning how many.
    pub fn sweep(&self, now_ns: u64) -> usize {
        self.shards.iter().map(|s| lock(s).sweep(now_ns)).sum()
    }

    /// Drops every key.
    pub fn clear(&self) {
        for s in self.shards.iter() {
            let mut s = lock(s);
            s.map.clear();
            s.used = 0;
            s.next_expiry = u64::MAX;
        }
    }

    /// How many live keys there are, how many of them expire, and the
    /// bytes charged for every key held, expired or not.
    pub fn stats(&self, now_ns: u64) -> KeyspaceStats {
        let mut st = KeyspaceStats::default();
        for s in self.shards.iter() {
            let s = lock(s);
            st.used_memory += s.used;
            for e in s.map.values().filter(|e| e.live(now_ns)) {
                st.keys += 1;
                st.expires += usize::from(e.expires != 0);
            }
        }
        st
    }

    /// The most bytes the keys may be charged.
    pub fn max_memory(&self) -> usize {
        self.max_memory
    }
}

/// What [`Keyspace::stats`] counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KeyspaceStats {
    /// Live keys.
    pub keys: usize,
    /// Live keys with an expiry.
    pub expires: usize,
    /// Bytes charged for every key held.
    pub used_memory: usize,
}

fn lock(m: &Mutex<Shard>) -> MutexGuard<'_, Shard> {
    // A shard's state is whole between statements that can panic, so a
    // poisoned lock is still a consistent shard.
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// redis-cell's answer to `CL.THROTTLE`. See the [module
/// documentation](self#clthrottle).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Throttle {
    /// Whether the request was refused.
    pub limited: bool,
    /// `max_burst + 1`.
    pub limit: i64,
    /// What remains of the limit.
    pub remaining: i64,
    /// Seconds until a retry can succeed, `-1` when allowed or never.
    pub retry_after: i64,
    /// Seconds until the limit is whole.
    pub reset_after: i64,
}

/// redis-cell's whole seconds: truncated, then one more when there is a
/// millisecond part.
fn cell_seconds(ns: i128) -> i64 {
    let ns_s = i128::from(NS_PER_S);
    let s = ns / ns_s;
    let ms = (ns % ns_s) / i128::from(NS_PER_MS);
    i64::try_from(s + i128::from(ms > 0)).unwrap_or(i64::MAX)
}

/// Errors and the messages they are answered with.
mod msg {
    pub const NOT_INT: &str = "ERR value is not an integer or out of range";
    pub const OVERFLOW: &str = "ERR increment or decrement would overflow";
    pub const SYNTAX: &str = "ERR syntax error";
    pub const OOM: &str = "OOM command not allowed when used memory > 'maxmemory'.";
    pub const ZERO_RATE: &str = "ERR Zero rates are not supported";
    pub const NOT_TAT: &str = "ERR Existing value at key is not a valid rate limit value";
    pub const CELL_RANGE: &str = "ERR CL.THROTTLE max_burst, count, period and quantity must be at least 0, \
         and the rate's times must fit in 64 bits of nanoseconds";
    pub const SCRIPTS: &str = "ERR edgefront does not run scripts: limit with CL.THROTTLE, \
        or INCR and EXPIRE (in MULTI if they must go together)";
    pub const WATCH: &str = "ERR edgefront does not support WATCH: send INCR and EXPIRE in MULTI, \
        each command is atomic on its own";
    pub const PUBSUB: &str = "ERR edgefront does not serve pub/sub";
    pub const ZSET: &str = "ERR edgefront does not serve sorted sets: use CL.THROTTLE for a \
        smooth limit, or INCR and EXPIRE for a fixed window";
}

/// The commands [`RedisCommands`] answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cmd {
    Throttle,
    Incr,
    Decr,
    IncrBy,
    DecrBy,
    Expire,
    PExpire,
    Ttl,
    PTtl,
    Persist,
    Get,
    MGet,
    Set,
    SetEx,
    PSetEx,
    Del,
    Exists,
    Ping,
    Echo,
    Info,
    Time,
    DbSize,
    Select,
    FlushDb,
    FlushAll,
    Client,
    Unwatch,
    /// A Redis command that edgefront refuses with this message.
    Refused(&'static str),
}

/// Each command's name as Redis reports it, its arity in Redis's
/// convention (`n`: exactly `n` arguments with the name, `-n`: at least
/// `n`), and what it is.
const COMMANDS: &[(&str, i32, Cmd)] = &[
    ("cl.throttle", -5, Cmd::Throttle),
    ("incr", 2, Cmd::Incr),
    ("decr", 2, Cmd::Decr),
    ("incrby", 3, Cmd::IncrBy),
    ("decrby", 3, Cmd::DecrBy),
    ("expire", -3, Cmd::Expire),
    ("pexpire", -3, Cmd::PExpire),
    ("ttl", 2, Cmd::Ttl),
    ("pttl", 2, Cmd::PTtl),
    ("persist", 2, Cmd::Persist),
    ("get", 2, Cmd::Get),
    ("mget", -2, Cmd::MGet),
    ("set", -3, Cmd::Set),
    ("setex", 4, Cmd::SetEx),
    ("psetex", 4, Cmd::PSetEx),
    ("del", -2, Cmd::Del),
    ("exists", -2, Cmd::Exists),
    ("ping", -1, Cmd::Ping),
    ("echo", 2, Cmd::Echo),
    ("info", -1, Cmd::Info),
    ("time", 1, Cmd::Time),
    ("dbsize", 1, Cmd::DbSize),
    ("select", 2, Cmd::Select),
    ("flushdb", -1, Cmd::FlushDb),
    ("flushall", -1, Cmd::FlushAll),
    ("client", -2, Cmd::Client),
    ("unwatch", 1, Cmd::Unwatch),
    ("eval", -3, Cmd::Refused(msg::SCRIPTS)),
    ("evalsha", -3, Cmd::Refused(msg::SCRIPTS)),
    ("eval_ro", -3, Cmd::Refused(msg::SCRIPTS)),
    ("evalsha_ro", -3, Cmd::Refused(msg::SCRIPTS)),
    ("script", -2, Cmd::Refused(msg::SCRIPTS)),
    ("fcall", -3, Cmd::Refused(msg::SCRIPTS)),
    ("fcall_ro", -3, Cmd::Refused(msg::SCRIPTS)),
    ("function", -2, Cmd::Refused(msg::SCRIPTS)),
    ("watch", -2, Cmd::Refused(msg::WATCH)),
    ("subscribe", -2, Cmd::Refused(msg::PUBSUB)),
    ("psubscribe", -2, Cmd::Refused(msg::PUBSUB)),
    ("publish", 3, Cmd::Refused(msg::PUBSUB)),
    ("zadd", -4, Cmd::Refused(msg::ZSET)),
    ("zcard", 2, Cmd::Refused(msg::ZSET)),
    ("zcount", 4, Cmd::Refused(msg::ZSET)),
    ("zrange", -4, Cmd::Refused(msg::ZSET)),
    ("zremrangebyscore", 4, Cmd::Refused(msg::ZSET)),
];

/// The name of every command [`RedisCommands`] answers, served or
/// refused with an error naming what to use instead, in lower case.
/// [`resp::serve`](super::resp::serve) answers `HELLO`, `AUTH`, `QUIT`,
/// `MULTI`, `EXEC` and `DISCARD` before they reach it.
pub fn command_names() -> impl Iterator<Item = &'static str> {
    COMMANDS.iter().map(|(n, ..)| *n)
}

fn lookup(name: &[u8]) -> Option<(&'static str, i32, Cmd)> {
    COMMANDS
        .iter()
        .find(|(n, ..)| n.as_bytes().eq_ignore_ascii_case(name))
        .copied()
}

/// Redis's error for a command it does not know.
fn unknown(cmd: &Command<'_>) -> String {
    let mut m = String::from("ERR unknown command '");
    push_lossy(&mut m, cmd.name(), 128);
    m.push_str("', with args beginning with: ");
    for a in cmd.args().skip(1) {
        if m.len() >= 256 {
            break;
        }
        m.push('\'');
        push_lossy(&mut m, a, 128);
        m.push_str("' ");
    }
    m
}

/// Appends at most `max` bytes of `b`, as text with anything that would
/// break the error line replaced.
fn push_lossy(m: &mut String, b: &[u8], max: usize) {
    let b = &b[..b.len().min(max)];
    for c in String::from_utf8_lossy(b).chars() {
        m.push(if c.is_control() { ' ' } else { c });
    }
}

/// Checks `cmd` against the table, returning what it is or the error
/// Redis answers.
fn resolve(cmd: &Command<'_>) -> Result<Cmd, String> {
    let Some((name, arity, kind)) = lookup(cmd.name()) else {
        return Err(unknown(cmd));
    };
    let n = cmd.len() as i64;
    let a = i64::from(arity);
    if (a >= 0 && n != a) || (a < 0 && n < -a) {
        return Err(format!(
            "ERR wrong number of arguments for '{name}' command"
        ));
    }
    Ok(kind)
}

/// The Redis front end's commands, answered from one [`Keyspace`] shared
/// by every connection. See the [module documentation](self).
pub struct RedisCommands {
    keys: Keyspace,
    clock: Arc<dyn Clock>,
    started_ns: u64,
}

impl std::fmt::Debug for RedisCommands {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RedisCommands")
            .field("keys", &self.keys)
            .finish_non_exhaustive()
    }
}

impl RedisCommands {
    /// Commands on an empty keyspace, read with [`UnixClock`].
    pub fn new(options: &KeyspaceOptions) -> RedisCommands {
        RedisCommands::with_clock(options, Arc::new(UnixClock::new()))
    }

    /// Commands on an empty keyspace, read with `clock`, which counts
    /// nanoseconds since the Unix epoch.
    pub fn with_clock(options: &KeyspaceOptions, clock: Arc<dyn Clock>) -> RedisCommands {
        let started_ns = clock.now_ns();
        RedisCommands {
            keys: Keyspace::new(options),
            clock,
            started_ns,
        }
    }

    /// The keyspace.
    pub fn keyspace(&self) -> &Keyspace {
        &self.keys
    }

    /// Drops the expired keys, returning how many: for a server to run
    /// now and then.
    pub fn sweep(&self) -> usize {
        self.keys.sweep(self.clock.now_ns())
    }

    /// `CL.THROTTLE key max_burst count period quantity` at `now_ns`.
    pub fn throttle(
        &self,
        key: &[u8],
        max_burst: i64,
        count: i64,
        period: i64,
        quantity: i64,
        now_ns: u64,
    ) -> Result<Throttle, &'static str> {
        if max_burst < 0 || count < 0 || period < 0 || quantity < 0 {
            return Err(msg::CELL_RANGE);
        }
        if count == 0 || period == 0 {
            return Err(msg::ZERO_RATE);
        }
        // redis-cell's Rate::per_period, in floating point.
        let period_ns = i128::from(period) * i128::from(NS_PER_S);
        let emission = (period_ns as f64 / count as f64) as i64;
        if emission == 0 {
            return Err(msg::ZERO_RATE);
        }
        let range = |x: i128| {
            i64::try_from(x)
                .map(i128::from)
                .map_err(|_| msg::CELL_RANGE)
        };
        let emission = i128::from(emission);
        let dvt = range(emission * (i128::from(max_burst) + 1))?;
        let increment = range(emission * i128::from(quantity))?;
        let now = i128::from(now_ns);
        let limit = max_burst + 1;

        let step = self
            .keys
            .update(key, now_ns, |cur| {
                let tat = match cur {
                    None => now,
                    Some(e) => match e.val {
                        Val::Int(t) if t >= 0 => i128::from(t),
                        _ => return Err(msg::NOT_TAT),
                    },
                };
                let new_tat = range(tat.max(now) + increment)?;
                let allow_at = new_tat - dvt;
                let diff = now - allow_at;
                if diff < 0 {
                    let retry = if increment <= dvt { Some(-diff) } else { None };
                    return Ok((true, retry, tat - now));
                }
                let ttl = new_tat - now;
                *cur = (ttl > 0).then_some(Entry {
                    val: Val::Int(new_tat as i64),
                    expires: new_tat as u64,
                });
                Ok((false, None, ttl))
            })
            .map_err(|_| msg::OOM)?;
        let (limited, retry, ttl) = step?;
        let next = dvt - ttl;
        let mut remaining = 0;
        if next > -emission {
            let (next_us, emission_us) = (next / 1000, emission / 1000);
            remaining = if emission_us > 0 {
                (next_us as f64 / emission_us as f64) as i64
            } else {
                (next / emission) as i64
            };
        }
        Ok(Throttle {
            limited,
            limit,
            remaining,
            retry_after: retry.map_or(-1, cell_seconds),
            reset_after: cell_seconds(ttl),
        })
    }

    fn run(&self, kind: Cmd, session: &mut Session, cmd: &Command<'_>, out: &mut Encoder<'_>) {
        let now = self.clock.now_ns();
        let arg = |i: usize| cmd.arg(i).unwrap_or_default();
        match kind {
            Cmd::Throttle => self.cl_throttle(cmd, now, out),
            Cmd::Incr => self.incr(arg(1), Some(1), now, out),
            Cmd::Decr => self.incr(arg(1), Some(-1), now, out),
            Cmd::IncrBy => self.incr(arg(1), parse_int(arg(2)), now, out),
            Cmd::DecrBy => match parse_int(arg(2)) {
                Some(i64::MIN) => out.error("ERR decrement would overflow"),
                by => self.incr(arg(1), by.map(|n| -n), now, out),
            },
            Cmd::Expire => self.expire(cmd, NS_PER_S, "expire", now, out),
            Cmd::PExpire => self.expire(cmd, NS_PER_MS, "pexpire", now, out),
            Cmd::Ttl | Cmd::PTtl => {
                let ttl = self.keys.read(arg(1), now, |e| match e {
                    None => -2,
                    Some(e) if e.expires == 0 => -1,
                    Some(e) => {
                        let ms = (e.expires - now).div_ceil(NS_PER_MS);
                        let ms = i64::try_from(ms).unwrap_or(i64::MAX);
                        if kind == Cmd::PTtl {
                            ms
                        } else {
                            (ms + 500) / 1000
                        }
                    }
                });
                out.integer(ttl);
            }
            Cmd::Persist => {
                let r = self.keys.update(arg(1), now, |cur| match cur {
                    Some(e) if e.expires != 0 => {
                        e.expires = 0;
                        1
                    }
                    _ => 0,
                });
                out.integer(r.unwrap_or(0));
            }
            Cmd::Get => self.keys.read(arg(1), now, |e| match e {
                Some(e) => e.val.write(out),
                None => out.null(),
            }),
            Cmd::MGet => {
                out.array(cmd.len() - 1);
                for key in cmd.args().skip(1) {
                    self.keys.read(key, now, |e| match e {
                        Some(e) => e.val.write(out),
                        None => out.null(),
                    });
                }
            }
            Cmd::Set => self.set(cmd, now, out),
            Cmd::SetEx | Cmd::PSetEx => {
                let (unit, name) = if kind == Cmd::SetEx {
                    (NS_PER_S, "setex")
                } else {
                    (NS_PER_MS, "psetex")
                };
                let Some(v) = parse_int(arg(2)) else {
                    return out.error(msg::NOT_INT);
                };
                let Some(at) = deadline(v, unit, false, now) else {
                    return out.error(&format!("ERR invalid expire time in '{name}' command"));
                };
                let put = Put {
                    nx: false,
                    xx: false,
                    get: false,
                    ttl: Ttl::At(at),
                };
                self.put(arg(1), arg(3), &put, now, out);
            }
            Cmd::Del | Cmd::Exists => {
                let mut n = 0;
                for key in cmd.args().skip(1) {
                    let hit = if kind == Cmd::Del {
                        self.keys
                            .update(key, now, |cur| cur.take().is_some())
                            .unwrap_or(false)
                    } else {
                        self.keys.read(key, now, |e| e.is_some())
                    };
                    n += i64::from(hit);
                }
                out.integer(n);
            }
            Cmd::Ping => match cmd.len() {
                1 => out.simple("PONG"),
                2 => out.bulk(arg(1)),
                _ => out.error("ERR wrong number of arguments for 'ping' command"),
            },
            Cmd::Echo => out.bulk(arg(1)),
            Cmd::Info => self.info(cmd, now, out),
            Cmd::Time => {
                let us = now / 1000;
                let mut b = [0u8; 20];
                out.array(2);
                out.bulk(format_int((us / 1_000_000) as i64, &mut b));
                out.bulk(format_int((us % 1_000_000) as i64, &mut b));
            }
            Cmd::DbSize => out.integer(self.keys.stats(now).keys as i64),
            Cmd::Select => match parse_int(arg(1)) {
                Some(0) => out.simple("OK"),
                Some(_) => out.error("ERR DB index is out of range"),
                None => out.error(msg::NOT_INT),
            },
            Cmd::FlushDb | Cmd::FlushAll => {
                let mode_ok = match cmd.len() {
                    1 => true,
                    2 => {
                        arg(1).eq_ignore_ascii_case(b"ASYNC")
                            || arg(1).eq_ignore_ascii_case(b"SYNC")
                    }
                    _ => false,
                };
                if mode_ok {
                    self.keys.clear();
                    out.simple("OK");
                } else {
                    out.error(msg::SYNTAX);
                }
            }
            Cmd::Client => client(session, cmd, out),
            Cmd::Unwatch => out.simple("OK"),
            Cmd::Refused(m) => out.error(m),
        }
    }

    fn cl_throttle(&self, cmd: &Command<'_>, now: u64, out: &mut Encoder<'_>) {
        if cmd.len() > 6 {
            return out.error(
                "ERR Usage: cl.throttle <key> <max_burst> <count per period> <period> [<quantity>]",
            );
        }
        let mut n = [0i64; 4];
        for (i, slot) in n.iter_mut().enumerate() {
            let Some(a) = cmd.arg(i + 2) else {
                *slot = 1;
                continue;
            };
            match std::str::from_utf8(a)
                .ok()
                .and_then(|s| s.parse::<i64>().ok())
            {
                Some(v) => *slot = v,
                None => {
                    let mut m = String::from("ERR Couldn't parse as integer: ");
                    push_lossy(&mut m, a, 64);
                    return out.error(&m);
                }
            }
        }
        let key = cmd.arg(1).unwrap_or_default();
        match self.throttle(key, n[0], n[1], n[2], n[3], now) {
            Ok(t) => {
                out.array(5);
                out.integer(i64::from(t.limited));
                out.integer(t.limit);
                out.integer(t.remaining);
                out.integer(t.retry_after);
                out.integer(t.reset_after);
            }
            Err(e) => out.error(e),
        }
    }

    fn incr(&self, key: &[u8], by: Option<i64>, now: u64, out: &mut Encoder<'_>) {
        let Some(by) = by else {
            return out.error(msg::NOT_INT);
        };
        let r = self.keys.update(key, now, |cur| {
            let (old, expires) = match cur {
                None => (0, 0),
                Some(e) => (e.val.int().ok_or(msg::NOT_INT)?, e.expires),
            };
            let n = old.checked_add(by).ok_or(msg::OVERFLOW)?;
            *cur = Some(Entry {
                val: Val::Int(n),
                expires,
            });
            Ok(n)
        });
        match r {
            Ok(Ok(n)) => out.integer(n),
            Ok(Err(e)) => out.error(e),
            Err(OutOfMemory) => out.error(msg::OOM),
        }
    }

    fn expire(&self, cmd: &Command<'_>, unit: u64, name: &str, now: u64, out: &mut Encoder<'_>) {
        let Some(n) = parse_int(cmd.arg(2).unwrap_or_default()) else {
            return out.error(msg::NOT_INT);
        };
        let (mut nx, mut xx, mut gt, mut lt) = (false, false, false, false);
        for opt in cmd.args().skip(3) {
            let flag = if opt.eq_ignore_ascii_case(b"NX") {
                &mut nx
            } else if opt.eq_ignore_ascii_case(b"XX") {
                &mut xx
            } else if opt.eq_ignore_ascii_case(b"GT") {
                &mut gt
            } else if opt.eq_ignore_ascii_case(b"LT") {
                &mut lt
            } else {
                let mut m = String::from("ERR Unsupported option ");
                push_lossy(&mut m, opt, 64);
                return out.error(&m);
            };
            *flag = true;
        }
        if nx && (xx || gt || lt) {
            return out
                .error("ERR NX and XX, GT or LT options at the same time are not compatible");
        }
        if gt && lt {
            return out.error("ERR GT and LT options at the same time are not compatible");
        }
        // Redis's own bounds: the deadline in milliseconds must fit in
        // 64 bits; past that the command is refused.
        let unit_ms = i128::from(unit / NS_PER_MS);
        let at_ms = i128::from(n) * unit_ms + i128::from(now / NS_PER_MS);
        if i64::try_from(at_ms).is_err() || i64::try_from(i128::from(n) * unit_ms).is_err() {
            return out.error(&format!("ERR invalid expire time in '{name}' command"));
        }
        let delta = i128::from(n) * i128::from(unit);
        let at = now as i128 + delta;
        let r = self
            .keys
            .update(cmd.arg(1).unwrap_or_default(), now, |cur| {
                let Some(e) = cur else { return 0 };
                let at = if at <= now as i128 {
                    None
                } else {
                    Some(u64::try_from(at).unwrap_or(u64::MAX))
                };
                // A key with no expiry counts as expiring never, past any time.
                let current = if e.expires == 0 { u64::MAX } else { e.expires };
                let wanted = at.unwrap_or(0);
                let ok = !(nx && e.expires != 0
                    || xx && e.expires == 0
                    || gt && wanted <= current
                    || lt && wanted >= current);
                if !ok {
                    return 0;
                }
                match at {
                    Some(at) => e.expires = at,
                    None => *cur = None,
                }
                1
            });
        out.integer(r.unwrap_or(0));
    }

    fn set(&self, cmd: &Command<'_>, now: u64, out: &mut Encoder<'_>) {
        let mut put = Put {
            nx: false,
            xx: false,
            get: false,
            ttl: Ttl::None,
        };
        let mut i = 3;
        while let Some(opt) = cmd.arg(i) {
            let is = |s: &str| opt.eq_ignore_ascii_case(s.as_bytes());
            if is("NX") && !put.xx {
                put.nx = true;
            } else if is("XX") && !put.nx {
                put.xx = true;
            } else if is("GET") {
                put.get = true;
            } else if is("KEEPTTL") && put.ttl == Ttl::None {
                put.ttl = Ttl::Keep;
            } else if (is("EX") || is("PX") || is("EXAT") || is("PXAT")) && put.ttl == Ttl::None {
                let Some(v) = cmd.arg(i + 1) else {
                    return out.error(msg::SYNTAX);
                };
                let Some(v) = parse_int(v) else {
                    return out.error(msg::NOT_INT);
                };
                let (unit, absolute) = if is("EX") {
                    (NS_PER_S, false)
                } else if is("PX") {
                    (NS_PER_MS, false)
                } else if is("EXAT") {
                    (NS_PER_S, true)
                } else {
                    (NS_PER_MS, true)
                };
                let Some(at) = deadline(v, unit, absolute, now) else {
                    return out.error("ERR invalid expire time in 'set' command");
                };
                put.ttl = Ttl::At(at);
                i += 1;
            } else {
                return out.error(msg::SYNTAX);
            }
            i += 1;
        }
        let key = cmd.arg(1).unwrap_or_default();
        self.put(key, cmd.arg(2).unwrap_or_default(), &put, now, out);
    }

    /// Stores `value` under `key` as `SET` with `put`'s options does, and
    /// answers as it does.
    fn put(&self, key: &[u8], value: &[u8], put: &Put, now: u64, out: &mut Encoder<'_>) {
        let value = Val::from_bytes(value);
        let r = self.keys.update(key, now, |cur| {
            let old = cur.as_ref().map(|e| e.val.clone());
            let set = !(put.nx && cur.is_some() || put.xx && cur.is_none());
            if set {
                let expires = match put.ttl {
                    Ttl::None => 0,
                    Ttl::Keep => cur.as_ref().map_or(0, |e| e.expires),
                    Ttl::At(at) if at <= i128::from(now) => {
                        *cur = None;
                        return (old, true);
                    }
                    Ttl::At(at) => u64::try_from(at).unwrap_or(u64::MAX),
                };
                *cur = Some(Entry {
                    val: value,
                    expires,
                });
            }
            (old, set)
        });
        match r {
            Err(OutOfMemory) => out.error(msg::OOM),
            Ok((old, _)) if put.get => match old {
                Some(v) => v.write(out),
                None => out.null(),
            },
            Ok((_, true)) => out.simple("OK"),
            Ok((_, false)) => out.null(),
        }
    }

    fn info(&self, cmd: &Command<'_>, now: u64, out: &mut Encoder<'_>) {
        const SECTIONS: [&str; 5] = ["server", "clients", "memory", "persistence", "keyspace"];
        let all = cmd.len() == 1
            || cmd.args().skip(1).any(|a| {
                [b"all".as_slice(), b"default", b"everything"]
                    .iter()
                    .any(|s| a.eq_ignore_ascii_case(s))
            });
        let wanted = |s: &str| {
            all || cmd
                .args()
                .skip(1)
                .any(|a| a.eq_ignore_ascii_case(s.as_bytes()))
        };
        let st = self.keys.stats(now);
        let mut t = String::new();
        for s in SECTIONS.into_iter().filter(|s| wanted(s)) {
            if !t.is_empty() {
                t.push_str("\r\n");
            }
            let _ = match s {
                "server" => write!(
                    t,
                    "# Server\r\nredis_version:{REDIS_VERSION}\r\nredis_mode:standalone\r\n\
                     server_name:edgefront\r\nedgefront_version:{}\r\narch_bits:64\r\n\
                     process_id:{}\r\nuptime_in_seconds:{}\r\n",
                    env!("CARGO_PKG_VERSION"),
                    std::process::id(),
                    now.saturating_sub(self.started_ns) / NS_PER_S,
                ),
                "clients" => write!(t, "# Clients\r\nmaxclients:0\r\n"),
                "memory" => write!(
                    t,
                    "# Memory\r\nused_memory:{}\r\nmaxmemory:{}\r\nmaxmemory_policy:noeviction\r\n",
                    st.used_memory,
                    self.keys.max_memory(),
                ),
                "persistence" => write!(t, "# Persistence\r\nloading:0\r\n"),
                _ if st.keys > 0 => write!(
                    t,
                    "# Keyspace\r\ndb0:keys={},expires={},avg_ttl=0\r\n",
                    st.keys, st.expires,
                ),
                _ => write!(t, "# Keyspace\r\n"),
            };
        }
        out.verbatim(*b"txt", t.as_bytes());
    }
}

/// What a `SET` keeps of the key's old expiry, or the new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ttl {
    None,
    Keep,
    /// Unix nanoseconds.
    At(i128),
}

/// How `SET`, `SETEX` and `PSETEX` store a value.
#[derive(Debug)]
struct Put {
    nx: bool,
    xx: bool,
    get: bool,
    ttl: Ttl,
}

/// The deadline in Unix nanoseconds of an expiry of `v` units of `unit`
/// nanoseconds from `now`, or since the epoch when `absolute`, or `None`
/// where Redis refuses it: not positive, or past 64 bits of milliseconds.
fn deadline(v: i64, unit: u64, absolute: bool, now: u64) -> Option<i128> {
    let ms = i128::from(v) * i128::from(unit / NS_PER_MS);
    let base_ms = if absolute {
        0
    } else {
        i128::from(now / NS_PER_MS)
    };
    if v <= 0 || i64::try_from(ms + base_ms).is_err() {
        return None;
    }
    let ns = i128::from(v) * i128::from(unit);
    Some(if absolute { ns } else { i128::from(now) + ns })
}

/// `CLIENT ID`, `GETNAME`, `SETNAME` and `SETINFO`.
fn client(session: &mut Session, cmd: &Command<'_>, out: &mut Encoder<'_>) {
    let sub = cmd.arg(1).unwrap_or_default();
    let is = |s: &str| sub.eq_ignore_ascii_case(s.as_bytes());
    let wrong = |out: &mut Encoder<'_>, name: &str| {
        out.error(&format!(
            "ERR wrong number of arguments for 'client|{name}' command"
        ));
    };
    if is("ID") {
        if cmd.len() != 2 {
            return wrong(out, "id");
        }
        out.integer(session.id() as i64);
    } else if is("GETNAME") {
        if cmd.len() != 2 {
            return wrong(out, "getname");
        }
        match session.name() {
            Some(n) => out.bulk(n),
            None => out.null(),
        }
    } else if is("SETNAME") {
        if cmd.len() != 3 {
            return wrong(out, "setname");
        }
        match session.set_name(cmd.arg(2).unwrap_or_default()) {
            Ok(()) => out.simple("OK"),
            Err(e) => out.error(e),
        }
    } else if is("SETINFO") {
        if cmd.len() != 4 {
            return wrong(out, "setinfo");
        }
        let attr = cmd.arg(2).unwrap_or_default();
        if attr.eq_ignore_ascii_case(b"LIB-NAME") || attr.eq_ignore_ascii_case(b"LIB-VER") {
            out.simple("OK");
        } else {
            let mut m = String::from("ERR Unrecognized option '");
            push_lossy(&mut m, attr, 64);
            m.push('\'');
            out.error(&m);
        }
    } else {
        let mut m = String::from("ERR unknown subcommand '");
        push_lossy(&mut m, sub, 64);
        m.push_str("'. Try CLIENT HELP.");
        out.error(&m);
    }
}

impl CommandHandler for RedisCommands {
    fn call(&self, session: &mut Session, cmd: &Command<'_>, out: &mut Encoder<'_>) {
        match resolve(cmd) {
            Ok(kind) => self.run(kind, session, cmd, out),
            Err(e) => out.error(&e),
        }
    }

    fn check(&self, cmd: &Command<'_>) -> Result<(), String> {
        resolve(cmd).map(|_| ())
    }
}

#[cfg(test)]
mod tests;
