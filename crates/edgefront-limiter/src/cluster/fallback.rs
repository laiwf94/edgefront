//! Local budgets while a key's owner is out of reach, and reconciliation
//! when it returns.
//!
//! Normally a node forwards every decision to the key's owner
//! ([`super::forward`]), so the owner's bucket sees the whole cluster's
//! traffic. When the owner cannot be reached (a forward times out, or the
//! network is partitioned) the node must still answer, and it must not
//! hand out the whole limit on its own: every node that has lost the owner
//! would do the same. [`Fallback`] decides those keys locally from a
//! *share*: the key's rate and burst divided by the cluster's members
//! ([`share`]), so however the members are split, together they allow at
//! most the limit.
//!
//! # Whom to count
//!
//! A partition looks to each side like the other side died: SWIM marks
//! the unreachable members dead. Dividing by the members alive *now* would
//! give each side the whole limit. [`Fallback`] divides instead by the
//! members seen alive within [`FallbackConfig::member_memory`]: a member
//! keeps counting, and keeps its keys on the ring ([`Fallback::ring_members`]),
//! until it has been gone that long. A member gone longer is taken to be
//! gone for good, and the limit is shared among the rest again.
//!
//! The owner divides too. While some remembered members are unreachable,
//! an owner decides its keys at the share of the members it can reach
//! ([`Fallback::scale_owner`] sets it on the owner's
//! [`super::forward::RateTables`]), since the members it cannot reach are
//! deciding the same keys from their own shares. With `n` members of
//! which `m` are on one side, that side allows `m/n` of the limit: its
//! owners at `m/n`, its nodes cut off from other owners at `1/n` each.
//!
//! # Probing and reconciliation
//!
//! After a forward to an owner fails ([`Fallback::failed`]),
//! [`Fallback::route`] sends that owner's keys to the local budget, and
//! once every [`FallbackConfig::probe_interval`] lets one decision through
//! to probe it. That is, unless the membership still holds the owner
//! reachable: then the owner holds this node reachable too, as far as
//! anyone can tell, and decides at a share that leaves nothing for this
//! node's local budget, so every token granted locally would be on top of
//! the limit. A failure the membership has not noticed (a batch lost
//! three times, an owner busy for a moment) sends only the decisions
//! whose forward failed to the local budget, and the rest keep going to
//! the owner; the local grants are charged with its next answer. Once the
//! membership holds the owner unreachable, its keys are decided locally. When a forward is answered again ([`Fallback::reached`]),
//! the node hands over what it granted meanwhile: one [`Charge`] per key,
//! of the tokens its local bucket has not yet won back, which the caller
//! sends with [`super::forward::Forwarding::charge`]. The owner books them
//! whether its bucket has them or not ([`super::forward::Op::Charge`]), so
//! its bucket owes what the cluster spent and the limit converges within
//! the time the bucket takes to refill: a second for a burst of one
//! second's tokens. A charge that cannot be delivered goes back into the
//! local bucket ([`Fallback::restore`]) and is handed over next time.
//!
//! The local budget is in memory only, bounded by
//! [`FallbackConfig::max_keys`]; buckets that have refilled are dropped by
//! [`Fallback::sweep`] and owe nothing.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use super::forward::{Item, MAX_KEY_LEN, RateTables, Refusal};
use crate::gcra::{Decision, Gcra, Rate};
use crate::siphash::{KEY_LEN, random_key, siphash13};

const SHARDS: usize = 16;

/// `rate` scaled by `num / den`: the same tokens per period times
/// `num / den`, exactly, and the burst times `num / den` rounded down but
/// at least one token. A fraction of one or more leaves `rate` as it is.
///
/// The rate is kept exact by scaling the period rather than dividing the
/// tokens: a fifth of 3 a second is 3 every 5 seconds, not 0 a second.
/// The burst is rounded down so that `den` shares together never hold more
/// than the whole burst; only a burst smaller than `den` is rounded up to
/// one token, so `den` shares may then start with `den - burst` tokens
/// more than the whole, and refill no faster than it.
pub fn share(rate: Rate, num: usize, den: usize) -> Rate {
    let (num, den) = (num as u128, den.max(1) as u128);
    if num >= den {
        return rate;
    }
    let mut tokens = u128::from(rate.tokens) * num;
    let mut period = u128::from(rate.period_ns) * den;
    let g = gcd(tokens, period);
    if g > 1 {
        tokens /= g;
        period /= g;
    }
    // Rates too fine to hold in 64 bits lose their lowest bits, both
    // halves alike, so the ratio stays within a part in 2^63.
    while tokens > u128::from(u64::MAX) || period > u128::from(u64::MAX) {
        tokens = (tokens >> 1).max(u128::from(rate.tokens != 0));
        period = (period >> 1).max(u128::from(rate.period_ns != 0));
    }
    let burst = (u128::from(rate.burst) * num / den) as u64;
    Rate::new(
        tokens as u64,
        period as u64,
        burst.max(u64::from(rate.burst != 0)),
    )
}

fn gcd(mut a: u128, mut b: u128) -> u128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// How a [`Fallback`] counts members, probes owners and bounds its keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallbackConfig {
    /// How long a member keeps counting toward the shares, and keeps its
    /// keys, after it was last seen alive. A partition shorter than this
    /// keeps each side to its share; a member gone longer is taken to have
    /// left. At least a second.
    pub member_memory: Duration,
    /// How often one decision for an unreachable owner is forwarded to see
    /// whether it is back. Above zero.
    pub probe_interval: Duration,
    /// Most keys with a local bucket at once. A new key past this is
    /// refused ([`Refusal::Full`]) and the caller applies its own policy.
    pub max_keys: usize,
}

impl Default for FallbackConfig {
    fn default() -> Self {
        FallbackConfig {
            member_memory: Duration::from_secs(60),
            probe_interval: Duration::from_millis(250),
            max_keys: 65_536,
        }
    }
}

/// A [`FallbackConfig`] out of range.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackError {
    MemberMemory,
    ProbeInterval,
    MaxKeys,
}

impl fmt::Display for FallbackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            FallbackError::MemberMemory => "member_memory must be at least a second",
            FallbackError::ProbeInterval => "probe_interval must be above zero",
            FallbackError::MaxKeys => "max_keys must be above zero",
        })
    }
}

impl std::error::Error for FallbackError {}

/// Where to decide a key whose owner is another node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    /// Forward to the owner.
    Forward,
    /// The owner was unreachable and it is time to try it again: forward
    /// this decision, and fall back locally if it fails too.
    Probe,
    /// The owner is unreachable: decide from the local budget.
    Local,
}

/// Tokens granted from a local budget while `owner` was out of reach,
/// owed to its bucket for `item.key`: send `item` with
/// [`super::forward::Forwarding::charge`]. `item.rate` is the key's whole
/// rate, as the owner keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Charge {
    pub owner: Arc<str>,
    pub item: Item,
}

/// What a [`Fallback`] has done, since it was made.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FallbackStats {
    /// Decisions made from local budgets.
    pub decided: u64,
    /// Of those, allowed.
    pub allowed: u64,
    /// Decisions refused: a bad key or rate, or no room for a new key.
    pub refused: u64,
    /// Times an owner was marked unreachable.
    pub failures: u64,
    /// Probes let through to unreachable owners.
    pub probes: u64,
    /// Times an unreachable owner was reached again.
    pub recoveries: u64,
    /// Charges handed over, and the tokens in them.
    pub charges: u64,
    pub charged_tokens: u64,
    /// Charges put back after they could not be delivered.
    pub restored: u64,
}

#[derive(Default)]
struct Counters {
    decided: AtomicU64,
    allowed: AtomicU64,
    refused: AtomicU64,
    failures: AtomicU64,
    probes: AtomicU64,
    recoveries: AtomicU64,
    charges: AtomicU64,
    charged_tokens: AtomicU64,
    restored: AtomicU64,
}

fn bump(c: &AtomicU64, n: u64) {
    c.fetch_add(n, Ordering::Relaxed);
}

/// An unreachable owner.
struct Down {
    /// When the next probe may go, in the caller's nanoseconds.
    next_probe: AtomicU64,
}

/// A key's local budget.
struct Bucket {
    owner: Arc<str>,
    /// The key's whole rate, as its owner keeps it.
    rate: Rate,
    /// This node's share of it, which `gcra` runs at.
    share: Rate,
    gcra: Gcra,
}

impl Bucket {
    /// Tokens granted that the bucket has not yet won back.
    fn owed(&self, now_ns: u64) -> u64 {
        self.share.burst.saturating_sub(self.gcra.remaining(now_ns))
    }
}

/// One shard of the local buckets, by key.
type Buckets = HashMap<Box<[u8]>, Bucket>;

/// Who is in the cluster, as far as the shares go.
#[derive(Debug, Default)]
struct Census {
    /// Every remembered member, with when it was last seen alive.
    seen: BTreeMap<String, u64>,
    reachable: usize,
}

/// Local budgets for keys whose owner is out of reach, the cluster
/// census they are divided by, and the reconciliation that hands their
/// spending to the owner when it returns. Shared by every task that
/// decides: all methods take `&self`.
pub struct Fallback {
    memory_ns: u64,
    probe_ns: u64,
    max_keys: usize,
    census: Mutex<Census>,
    /// Remembered members, at least one.
    members: AtomicUsize,
    /// Of those, reachable now, at least one.
    reachable: AtomicUsize,
    /// The ids of the members reachable at the last observation.
    up: RwLock<HashSet<String>>,
    down: RwLock<HashMap<Arc<str>, Down>>,
    shards: Box<[Mutex<Buckets>]>,
    shard_key: [u8; KEY_LEN],
    keys: AtomicUsize,
    counters: Counters,
}

impl fmt::Debug for Fallback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fallback")
            .field("members", &self.members())
            .field("reachable", &self.reachable())
            .field("keys", &self.keys())
            .finish_non_exhaustive()
    }
}

fn nanos(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Fallback {
    /// A fallback with `cfg`, counting one member (this node) until
    /// [`Fallback::observe`] says otherwise.
    pub fn new(cfg: FallbackConfig) -> Result<Fallback, FallbackError> {
        if cfg.member_memory < Duration::from_secs(1) {
            return Err(FallbackError::MemberMemory);
        }
        if cfg.probe_interval.is_zero() {
            return Err(FallbackError::ProbeInterval);
        }
        if cfg.max_keys == 0 {
            return Err(FallbackError::MaxKeys);
        }
        Ok(Fallback {
            memory_ns: nanos(cfg.member_memory),
            probe_ns: nanos(cfg.probe_interval),
            max_keys: cfg.max_keys,
            census: Mutex::new(Census::default()),
            members: AtomicUsize::new(1),
            reachable: AtomicUsize::new(1),
            up: RwLock::new(HashSet::new()),
            down: RwLock::new(HashMap::new()),
            shards: (0..SHARDS).map(|_| Mutex::new(HashMap::new())).collect(),
            shard_key: random_key(),
            keys: AtomicUsize::new(0),
            counters: Counters::default(),
        })
    }

    // -----------------------------------------------------------------
    // The census

    /// Records the membership as this node sees it at `now_ns`: each
    /// member's id and whether it is reachable (for SWIM, alive: see
    /// [`Fallback::observe_swim`]). Pass this node too. A reachable member
    /// is remembered from now; an unreachable or unlisted one keeps
    /// counting until
    /// [`FallbackConfig::member_memory`] after it was last reachable.
    /// Returns the members counted and the reachable ones.
    pub fn observe<'a, I>(&self, now_ns: u64, members: I) -> (usize, usize)
    where
        I: IntoIterator<Item = (&'a str, bool)>,
    {
        let mut census = lock(&self.census);
        let mut reachable = 0;
        let mut ups = HashSet::new();
        for (id, up) in members {
            if up {
                reachable += 1;
                ups.insert(id.to_owned());
                match census.seen.get_mut(id) {
                    Some(t) => *t = (*t).max(now_ns),
                    None => {
                        census.seen.insert(id.to_owned(), now_ns);
                    }
                }
            }
        }
        let memory = self.memory_ns;
        census
            .seen
            .retain(|_, &mut seen| now_ns.saturating_sub(seen) <= memory);
        census.reachable = reachable;
        let n = census.seen.len().max(1);
        let m = reachable.clamp(1, n);
        self.members.store(n, Ordering::Relaxed);
        self.reachable.store(m, Ordering::Relaxed);
        *self.up.write().unwrap_or_else(|e| e.into_inner()) = ups;
        (n, m)
    }

    /// Whether `id` was reachable at the last [`Fallback::observe`].
    pub fn is_reachable(&self, id: &str) -> bool {
        self.up
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains(id)
    }

    /// [`Fallback::observe`] from edgefront-core's SWIM membership, which
    /// lists this node too. Only members SWIM holds alive are reachable: a
    /// suspect may be on the far side of a partition, and the owner's side
    /// is held to its share from the moment it is suspected.
    #[cfg(feature = "cluster")]
    pub fn observe_swim(
        &self,
        now_ns: u64,
        members: &[edgefront_core::cluster::swim::Member],
    ) -> (usize, usize) {
        use edgefront_core::cluster::swim::State;
        self.observe(
            now_ns,
            members
                .iter()
                .map(|m| (m.id.as_str(), m.state == State::Alive)),
        )
    }

    /// Members the shares are divided by: those seen alive within
    /// [`FallbackConfig::member_memory`], at least one.
    pub fn members(&self) -> usize {
        self.members.load(Ordering::Relaxed)
    }

    /// Of [`Fallback::members`], those reachable at the last
    /// [`Fallback::observe`], at least one.
    pub fn reachable(&self) -> usize {
        self.reachable.load(Ordering::Relaxed)
    }

    /// The remembered members' ids, sorted: build the ring from these
    /// (`Ring::new(cfg, ids.map(|id| (id, 1)))`), so that a member cut off
    /// by a partition keeps its keys, and the nodes that lost it decide
    /// them from their shares, rather than the keys moving to an owner on
    /// each side with the whole limit.
    pub fn ring_members(&self) -> Vec<String> {
        lock(&self.census).seen.keys().cloned().collect()
    }

    /// This node's share of `rate` for a key whose owner it cannot reach:
    /// one member's part.
    pub fn local_rate(&self, rate: Rate) -> Rate {
        share(rate, 1, self.members())
    }

    /// The rate an owner decides `rate`'s keys at: the whole rate while
    /// every member is reachable, else the reachable members' part.
    pub fn owner_rate(&self, rate: Rate) -> Rate {
        share(rate, self.reachable(), self.members())
    }

    /// Sets the owner's tables to [`Fallback::owner_rate`]: call after
    /// each [`Fallback::observe`].
    pub fn scale_owner(&self, tables: &RateTables) {
        tables.set_share(self.reachable(), self.members());
    }

    // -----------------------------------------------------------------
    // Owners

    /// Where to decide a key that `owner` owns, at `now_ns`. An owner
    /// that failed is still forwarded to while the last
    /// [`Fallback::observe`] held it reachable, since it then decides at
    /// a share that leaves nothing for a local budget: only a decision
    /// whose forward fails is decided locally.
    pub fn route(&self, owner: &str, now_ns: u64) -> Route {
        let down = self.down.read().unwrap_or_else(|e| e.into_inner());
        let Some(d) = down.get(owner) else {
            return Route::Forward;
        };
        if self.is_reachable(owner) {
            return Route::Forward;
        }
        let due = d.next_probe.load(Ordering::Acquire);
        if now_ns >= due
            && d.next_probe
                .compare_exchange(
                    due,
                    now_ns.saturating_add(self.probe_ns),
                    Ordering::AcqRel,
                    Ordering::Acquire,
                )
                .is_ok()
        {
            bump(&self.counters.probes, 1);
            return Route::Probe;
        }
        Route::Local
    }

    /// Records that a forward to `owner` got no answer at `now_ns`: its
    /// keys go to the local budget until a probe is answered.
    pub fn failed(&self, owner: &str, now_ns: u64) {
        let next = now_ns.saturating_add(self.probe_ns);
        let mut down = self.down.write().unwrap_or_else(|e| e.into_inner());
        match down.get(owner) {
            Some(d) => d.next_probe.store(next, Ordering::Release),
            None => {
                down.insert(
                    owner.into(),
                    Down {
                        next_probe: AtomicU64::new(next),
                    },
                );
                bump(&self.counters.failures, 1);
            }
        }
    }

    /// Whether `owner` is marked unreachable.
    pub fn is_down(&self, owner: &str) -> bool {
        self.down
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(owner)
    }

    /// Records that `owner` answered a forward at `now_ns`. If it was
    /// unreachable, its keys go back to it, and the tokens granted from
    /// their local buckets are returned as charges to send it; otherwise
    /// the list is empty.
    pub fn reached(&self, owner: &str, now_ns: u64) -> Vec<Charge> {
        if !self.is_down(owner) {
            return Vec::new();
        }
        let was_down = self
            .down
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(owner)
            .is_some();
        if !was_down {
            // Another task reconciled it first.
            return Vec::new();
        }
        bump(&self.counters.recoveries, 1);
        self.take_charges(now_ns, |b| &*b.owner == owner)
    }

    /// Hands over the charges of every key, whoever owns it, and empties
    /// the local budget: for a node leaving the cluster, or a ring change
    /// that gives the keys new owners.
    pub fn drain(&self, now_ns: u64) -> Vec<Charge> {
        self.take_charges(now_ns, |_| true)
    }

    fn take_charges(&self, now_ns: u64, mut pick: impl FnMut(&Bucket) -> bool) -> Vec<Charge> {
        let mut out = Vec::new();
        for shard in self.shards.iter() {
            let mut buckets = lock(shard);
            let before = buckets.len();
            buckets.retain(|key, b| {
                if !pick(b) {
                    return true;
                }
                let owed = b.owed(now_ns);
                if owed > 0 {
                    out.push(Charge {
                        owner: b.owner.clone(),
                        item: Item {
                            key: key.to_vec(),
                            cost: owed,
                            rate: b.rate,
                        },
                    });
                }
                false
            });
            self.keys
                .fetch_sub(before - buckets.len(), Ordering::Relaxed);
        }
        bump(&self.counters.charges, out.len() as u64);
        bump(
            &self.counters.charged_tokens,
            out.iter().map(|c| c.item.cost).sum(),
        );
        out
    }

    /// Puts back a charge that could not be delivered: its tokens are owed
    /// to the local bucket again, and go out with the owner's next
    /// charges. Refused like a decision when there is no room for the key.
    pub fn restore(&self, charge: &Charge, now_ns: u64) -> Result<(), Refusal> {
        bump(&self.counters.restored, 1);
        self.with_bucket(&charge.owner, &charge.item.key, charge.item.rate, |g| {
            g.book(now_ns, charge.item.cost);
            Ok(())
        })
    }

    // -----------------------------------------------------------------
    // Local decisions

    /// Takes `cost` tokens from `key`'s local budget at `now_ns`: its
    /// share of `rate`, one member's part. `owner` is the node that owns
    /// the key, whose charges these tokens become.
    pub fn decide(
        &self,
        owner: &str,
        key: &[u8],
        cost: u64,
        rate: Rate,
        now_ns: u64,
    ) -> Result<Decision, Refusal> {
        let got = self.with_bucket(owner, key, rate, |g| {
            g.take(now_ns, cost).map_err(Refusal::from)
        });
        bump(&self.counters.decided, 1);
        match got {
            Ok(d) => {
                if d.allowed {
                    bump(&self.counters.allowed, 1);
                }
                Ok(d)
            }
            Err(r) => {
                bump(&self.counters.refused, 1);
                Err(r)
            }
        }
    }

    fn with_bucket<T>(
        &self,
        owner: &str,
        key: &[u8],
        rate: Rate,
        f: impl FnOnce(&Gcra) -> Result<T, Refusal>,
    ) -> Result<T, Refusal> {
        if key.is_empty() || key.len() > MAX_KEY_LEN {
            return Err(Refusal::InvalidKey);
        }
        let want = self.local_rate(rate);
        let shard = &self.shards[siphash13(&self.shard_key, key) as usize % SHARDS];
        let mut buckets = lock(shard);
        if let Some(b) = buckets.get_mut(key) {
            if b.rate != rate || b.share != want {
                // The rate or the members changed: keep the debt as time
                // and run at the new share.
                b.gcra.reconfigure(&want).map_err(Refusal::from)?;
                b.rate = rate;
                b.share = want;
            }
            if &*b.owner != owner {
                b.owner = owner.into();
            }
            return f(&b.gcra);
        }
        let gcra = Gcra::new(&want).map_err(|_| Refusal::InvalidRate)?;
        if !self.claim_key() {
            return Err(Refusal::Full);
        }
        // A key is kept only once something was decided for it.
        match f(&gcra) {
            Ok(v) => {
                buckets.insert(
                    key.into(),
                    Bucket {
                        owner: owner.into(),
                        rate,
                        share: want,
                        gcra,
                    },
                );
                Ok(v)
            }
            Err(r) => {
                self.keys.fetch_sub(1, Ordering::Relaxed);
                Err(r)
            }
        }
    }

    /// Counts one more key, unless there are [`FallbackConfig::max_keys`].
    fn claim_key(&self) -> bool {
        let mut n = self.keys.load(Ordering::Relaxed);
        while n < self.max_keys {
            match self
                .keys
                .compare_exchange_weak(n, n + 1, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return true,
                Err(now) => n = now,
            }
        }
        false
    }

    /// Drops the buckets that have won back every token they granted:
    /// they owe nothing, and a new bucket would start where they are.
    /// Returns how many were dropped.
    pub fn sweep(&self, now_ns: u64) -> usize {
        let mut dropped = 0;
        for shard in self.shards.iter() {
            let mut buckets = lock(shard);
            let before = buckets.len();
            buckets.retain(|_, b| b.owed(now_ns) > 0);
            dropped += before - buckets.len();
        }
        self.keys.fetch_sub(dropped, Ordering::Relaxed);
        dropped
    }

    /// Keys with a local bucket.
    pub fn keys(&self) -> usize {
        self.keys.load(Ordering::Relaxed)
    }

    /// Counters since the fallback was made.
    pub fn stats(&self) -> FallbackStats {
        let c = &self.counters;
        let get = |a: &AtomicU64| a.load(Ordering::Relaxed);
        FallbackStats {
            decided: get(&c.decided),
            allowed: get(&c.allowed),
            refused: get(&c.refused),
            failures: get(&c.failures),
            probes: get(&c.probes),
            recoveries: get(&c.recoveries),
            charges: get(&c.charges),
            charged_tokens: get(&c.charged_tokens),
            restored: get(&c.restored),
        }
    }
}

#[cfg(test)]
mod tests;
