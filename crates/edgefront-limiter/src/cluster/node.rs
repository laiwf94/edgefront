//! A running cluster-limits node: every part of [`super`] wired together
//! on two UDP sockets.
//!
//! [`Node::start`] binds a socket for edgefront-core's SWIM membership and
//! one for forwarding, joins the cluster through its seeds, and from then
//! on keeps the rest in step with the membership:
//!
//! - the [`Fallback`]'s census, from every membership change and at least
//!   every [`NodeConfig::observe_every`], so a member cut off keeps
//!   counting toward the shares for [`FallbackConfig::member_memory`];
//! - the owner's [`RateTables`] at the share of the members it can reach
//!   ([`Fallback::scale_owner`]);
//! - the [`Ring`], built from the members the fallback remembers, and its
//!   fingerprint on every batch and reply;
//! - where each member's forwarding socket is, which a member announces in
//!   its SWIM metadata.
//!
//! [`Node::decide`] answers one request the way the simulated cluster in
//! `tests/cluster_accuracy.rs` does: a key this node owns is decided from
//! its own tables; any other key is forwarded to its owner, sealed by a
//! [`Sealer`], and decided from the local budget when the owner is out of
//! reach. When an owner answers again, what the local budget granted
//! meanwhile is charged to it. Each answer says which of the three paths
//! decided it ([`Path`]).
//!
//! The node needs a tokio runtime with time and I/O enabled.

use std::collections::HashMap;
use std::fmt;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use edgefront_core::cluster::swim::{self, Member, Membership, Settings, Swim};
use tokio::net::UdpSocket;
use tokio::sync::{Notify, watch};
use tokio::task::JoinHandle;

use super::fallback::{Charge, Fallback, FallbackConfig, FallbackError, FallbackStats, Route};
use super::forward::{
    self, Answer, ConfigError, ForwardConfig, ForwardError, ForwardStats, Forwarding, Item,
    MAX_KEY_LEN, RateTables, Refusal, ResponderConfig, ResponderStats, Seal,
};
use super::ring::{MAX_ID_LEN, Ring, RingConfig, RingError};
use super::wire::{Key, Sealer, WireConfig, WireConfigError, WireStats};
use crate::clock::{Clock, MonotonicClock};
use crate::gcra::{Decision, Rate};

/// The shortest SWIM key a node accepts: the membership's HMAC-SHA256
/// key, which should be as strong as its hash.
pub const MIN_SWIM_KEY: usize = 32;

/// How a node joins its cluster and shares its limits.
#[derive(Clone)]
pub struct NodeConfig {
    /// The node's name, unique in the cluster, 1 to [`MAX_ID_LEN`] bytes.
    pub id: String,
    /// Where the SWIM socket binds.
    pub swim_bind: SocketAddr,
    /// The SWIM address other members reach this node at. `None` takes the
    /// bound socket's address, which needs a bind address that is not
    /// unspecified.
    pub swim_advertise: Option<SocketAddr>,
    /// Where the forwarding socket binds.
    pub limit_bind: SocketAddr,
    /// The forwarding address other members send batches to, announced in
    /// SWIM's metadata and sealed into every datagram sent here. `None` as
    /// for [`NodeConfig::swim_advertise`].
    pub limit_advertise: Option<SocketAddr>,
    /// SWIM addresses to join through; none starts a cluster of one that
    /// others join.
    pub seeds: Vec<SocketAddr>,
    /// The membership's signing key, at least [`MIN_SWIM_KEY`] bytes,
    /// the same on every node.
    pub swim_key: Vec<u8>,
    /// SWIM's timing.
    pub swim: Settings,
    /// How the ring places keys, the same on every node.
    pub ring: RingConfig,
    /// The cluster key forwarding is sealed with.
    pub key: Key,
    /// How far a sealed datagram's time may be from this node's clock
    /// ([`WireConfig::max_age`]).
    pub wire_max_age: Duration,
    /// Senders whose replay windows are kept ([`WireConfig::max_senders`]).
    pub wire_max_senders: usize,
    pub forward: ForwardConfig,
    pub respond: ResponderConfig,
    pub fallback: FallbackConfig,
    /// Distinct rates the owner's tables track.
    pub max_rates: usize,
    /// Keys each of the owner's tables holds.
    pub entries_per_rate: u32,
    /// How often the census is taken when the membership has not changed,
    /// and how soon a member's absence starts to count: 10 ms to 1 s.
    pub observe_every: Duration,
}

impl fmt::Debug for NodeConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NodeConfig")
            .field("id", &self.id)
            .field("swim_bind", &self.swim_bind)
            .field("swim_advertise", &self.swim_advertise)
            .field("limit_bind", &self.limit_bind)
            .field("limit_advertise", &self.limit_advertise)
            .field("seeds", &self.seeds)
            .field("key", &self.key)
            .field("forward", &self.forward)
            .field("fallback", &self.fallback)
            .field("observe_every", &self.observe_every)
            .finish_non_exhaustive()
    }
}

impl NodeConfig {
    /// A node named `id` with the defaults: SWIM's and forwarding's
    /// timing, 64 rates of up to 65,536 keys each, a census every 50 ms.
    /// `ring_secret` derives the ring's placement seed
    /// ([`RingConfig::with_secret`]).
    pub fn new(
        id: &str,
        swim_bind: SocketAddr,
        limit_bind: SocketAddr,
        swim_key: &[u8],
        ring_secret: &[u8],
        key: Key,
    ) -> NodeConfig {
        NodeConfig {
            id: id.to_owned(),
            swim_bind,
            swim_advertise: None,
            limit_bind,
            limit_advertise: None,
            seeds: Vec::new(),
            swim_key: swim_key.to_vec(),
            swim: Settings::default(),
            ring: RingConfig::with_secret(ring_secret),
            key,
            wire_max_age: Duration::from_secs(30),
            wire_max_senders: 1024,
            forward: ForwardConfig::default(),
            respond: ResponderConfig::default(),
            fallback: FallbackConfig::default(),
            max_rates: 64,
            entries_per_rate: 65_536,
            observe_every: Duration::from_millis(50),
        }
    }

    /// Checks what can be checked before binding.
    pub fn validate(&self) -> Result<(), NodeError> {
        if self.id.is_empty() || self.id.len() > MAX_ID_LEN {
            return Err(NodeError::Id);
        }
        if self.swim_key.len() < MIN_SWIM_KEY {
            return Err(NodeError::SwimKey);
        }
        if !(Duration::from_millis(10)..=Duration::from_secs(1)).contains(&self.observe_every) {
            return Err(NodeError::ObserveEvery(self.observe_every));
        }
        if self.max_rates == 0 {
            return Err(NodeError::MaxRates);
        }
        for a in [self.swim_advertise, self.limit_advertise]
            .into_iter()
            .flatten()
        {
            if a.ip().is_unspecified() || a.port() == 0 {
                return Err(NodeError::Advertise(a));
            }
        }
        self.forward.validate().map_err(NodeError::Forward)?;
        Fallback::new(self.fallback.clone()).map_err(NodeError::Fallback)?;
        Ok(())
    }
}

/// Why a node did not start.
#[derive(Debug)]
pub enum NodeError {
    /// The id is empty or longer than [`MAX_ID_LEN`].
    Id,
    /// The SWIM key is shorter than [`MIN_SWIM_KEY`].
    SwimKey,
    ObserveEvery(Duration),
    MaxRates,
    /// An address to advertise is unspecified or has port 0: set
    /// [`NodeConfig::swim_advertise`] or [`NodeConfig::limit_advertise`]
    /// when binding to an unspecified address.
    Advertise(SocketAddr),
    Forward(ConfigError),
    Fallback(FallbackError),
    Ring(RingError),
    Wire(WireConfigError),
    Io(std::io::Error),
}

impl fmt::Display for NodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NodeError::Id => write!(f, "the node id must be 1 to {MAX_ID_LEN} bytes"),
            NodeError::SwimKey => {
                write!(f, "the SWIM key must be at least {MIN_SWIM_KEY} bytes")
            }
            NodeError::ObserveEvery(d) => {
                write!(f, "observe_every is {d:?}; it must be 10 ms to 1 s")
            }
            NodeError::MaxRates => f.write_str("max_rates must be at least 1"),
            NodeError::Advertise(a) => write!(
                f,
                "{a} cannot be advertised; give an address other members can reach"
            ),
            NodeError::Forward(e) => write!(f, "forwarding: {e}"),
            NodeError::Fallback(e) => write!(f, "fallback: {e}"),
            NodeError::Ring(e) => write!(f, "ring: {e}"),
            NodeError::Wire(e) => write!(f, "sealing: {e}"),
            NodeError::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for NodeError {}

impl From<std::io::Error> for NodeError {
    fn from(e: std::io::Error) -> NodeError {
        NodeError::Io(e)
    }
}

/// Which part of the node decided a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Path {
    /// This node owns the key.
    Owned,
    /// The owner decided it, over the network.
    Forwarded,
    /// The local budget decided it: the owner was out of reach, or did not
    /// own the key by its own ring.
    Local,
}

/// A decision and which path made it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NodeDecision {
    pub decision: Decision,
    pub path: Path,
}

/// What a node has done since it started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct NodeStats {
    /// Requests decided from this node's own tables.
    pub owned: u64,
    /// Requests the owner answered.
    pub forwarded: u64,
    /// Requests decided from the local budget.
    pub local: u64,
    /// Forwards with no answer after every retry.
    pub timed_out: u64,
    /// Forwards refused before they were sent (a queue or cap was full).
    pub not_sent: u64,
    /// Forwards the owner refused because its ring disagreed.
    pub not_owner: u64,
    /// Requests refused (an invalid key or rate, a cost above the burst,
    /// no room for the key).
    pub refused: u64,
    /// Charges the owner booked.
    pub charges_booked: u64,
    /// Charges put back into the local budget, undelivered.
    pub charges_restored: u64,
}

#[derive(Default)]
struct Counters {
    owned: AtomicU64,
    forwarded: AtomicU64,
    local: AtomicU64,
    timed_out: AtomicU64,
    not_sent: AtomicU64,
    not_owner: AtomicU64,
    refused: AtomicU64,
    charges_booked: AtomicU64,
    charges_restored: AtomicU64,
}

fn bump(a: &AtomicU64) {
    a.fetch_add(1, Ordering::Relaxed);
}

/// The membership as the node last took it: the ring and where each
/// member on it forwards from.
struct View {
    ring: Ring,
    members: Vec<String>,
    addrs: HashMap<String, SocketAddr>,
}

/// What the responder needs to decide a batch: shared with the forwarding
/// driver's task, so it holds nothing that holds the driver.
struct Owner {
    id: String,
    clock: MonotonicClock,
    tables: RateTables,
    view: RwLock<Arc<View>>,
}

impl Owner {
    fn view(&self) -> Arc<View> {
        self.view.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn now_ns(&self) -> u64 {
        self.clock.now_ns()
    }
}

struct Inner {
    owner: Arc<Owner>,
    fallback: Fallback,
    forwarding: Forwarding,
    sealer: Arc<Sealer>,
    ring_cfg: RingConfig,
    counters: Counters,
    swim_addr: SocketAddr,
}

/// A running cluster-limits node. Dropping it stops its tasks at once;
/// [`Node::leave`] leaves the cluster first.
pub struct Node {
    inner: Arc<Inner>,
    membership: Option<Membership>,
    members: watch::Receiver<Vec<Member>>,
    observer: Option<JoinHandle<()>>,
    stop: Arc<Notify>,
}

impl fmt::Debug for Node {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Node")
            .field("id", &self.inner.owner.id)
            .field("swim", &self.inner.swim_addr)
            .field("limit", &self.inner.sealer.config().address)
            .finish_non_exhaustive()
    }
}

fn advertised(socket: &UdpSocket, set: Option<SocketAddr>) -> Result<SocketAddr, NodeError> {
    let a = match set {
        Some(a) => a,
        None => socket.local_addr()?,
    };
    if a.ip().is_unspecified() || a.port() == 0 {
        return Err(NodeError::Advertise(a));
    }
    Ok(a)
}

impl Node {
    /// Binds both sockets, starts SWIM and forwarding, and joins through
    /// [`NodeConfig::seeds`]. Returns once the sockets are bound; the
    /// membership converges in the background ([`Node::members`]).
    pub async fn start(cfg: NodeConfig) -> Result<Node, NodeError> {
        cfg.validate()?;
        let swim_socket = UdpSocket::bind(cfg.swim_bind).await?;
        let limit_socket = UdpSocket::bind(cfg.limit_bind).await?;
        let swim_addr = advertised(&swim_socket, cfg.swim_advertise)?;
        let limit_addr = advertised(&limit_socket, cfg.limit_advertise)?;

        let mut wire = WireConfig::new(limit_addr);
        wire.max_age = cfg.wire_max_age;
        wire.max_senders = cfg.wire_max_senders;
        let sealer = Arc::new(Sealer::new(wire, cfg.key.clone()).map_err(NodeError::Wire)?);
        let fallback = Fallback::new(cfg.fallback.clone()).map_err(NodeError::Fallback)?;
        let ring = Ring::new(&cfg.ring, [(cfg.id.as_str(), 1)]).map_err(NodeError::Ring)?;
        let mut addrs = HashMap::new();
        addrs.insert(cfg.id.clone(), limit_addr);
        let owner = Arc::new(Owner {
            id: cfg.id.clone(),
            clock: MonotonicClock::new(),
            tables: RateTables::new(cfg.max_rates, cfg.entries_per_rate),
            view: RwLock::new(Arc::new(View {
                members: vec![cfg.id.clone()],
                ring,
                addrs,
            })),
        });

        let decider = owner.clone();
        let forwarding = forward::spawn(
            limit_socket,
            cfg.forward.clone(),
            cfg.respond.clone(),
            sealer.clone() as Arc<dyn Seal>,
            move |item| {
                let view = decider.view();
                if view.ring.owner(item.key) != Some(decider.id.as_str()) {
                    return Answer::Refused(Refusal::NotOwner);
                }
                decider.tables.decide(item, decider.now_ns())
            },
        )?;
        let fingerprint = owner.view().ring.fingerprint();
        forwarding.set_fingerprint(fingerprint).await;

        let seed = u64::from_le_bytes(crate::siphash::random_key()[..8].try_into().unwrap());
        let mut swim = Swim::new(
            &cfg.id,
            swim_addr,
            &limit_addr.to_string(),
            &cfg.swim_key,
            cfg.swim.clone(),
            seed,
        );
        swim.join(&cfg.seeds);
        let membership = swim::run(swim, swim_socket);
        let members = membership.members.clone();

        let inner = Arc::new(Inner {
            owner,
            fallback,
            forwarding,
            sealer,
            ring_cfg: cfg.ring.clone(),
            counters: Counters::default(),
            swim_addr,
        });
        inner.observe(&members.borrow().clone()).await;
        let stop = Arc::new(Notify::new());
        let observer = tokio::spawn(observe(
            inner.clone(),
            members.clone(),
            cfg.observe_every,
            stop.clone(),
        ));
        Ok(Node {
            inner,
            membership: Some(membership),
            members,
            observer: Some(observer),
            stop,
        })
    }

    /// The node's id.
    pub fn id(&self) -> &str {
        &self.inner.owner.id
    }

    /// The SWIM address other members reach this node at: a seed for
    /// nodes that join after it.
    pub fn swim_addr(&self) -> SocketAddr {
        self.inner.swim_addr
    }

    /// The forwarding address other members send batches to.
    pub fn limit_addr(&self) -> SocketAddr {
        self.inner.sealer.config().address
    }

    /// The members SWIM believes alive, suspects included, this node
    /// first.
    pub fn members(&self) -> Vec<Member> {
        self.members.borrow().clone()
    }

    /// The ids on the ring: the members the fallback remembers.
    pub fn ring_members(&self) -> Vec<String> {
        self.inner.owner.view().members.clone()
    }

    /// The ring's fingerprint, the same on every node that agrees on the
    /// membership.
    pub fn ring_fingerprint(&self) -> u64 {
        self.inner.owner.view().ring.fingerprint()
    }

    /// The member that owns `key`.
    pub fn owner_of(&self, key: &[u8]) -> Option<String> {
        self.inner.owner.view().ring.owner(key).map(str::to_owned)
    }

    /// The share the owner's tables run at: `(reachable, members)`, or
    /// `(1, 1)` for the whole rate.
    pub fn share(&self) -> (usize, usize) {
        match self.inner.owner.tables.share() {
            (num, den) if num >= den => (1, 1),
            share => share,
        }
    }

    /// The sealer, for key rotation ([`Sealer::add_key`],
    /// [`Sealer::use_key`], [`Sealer::remove_key`]).
    pub fn sealer(&self) -> &Sealer {
        &self.inner.sealer
    }

    /// Takes `cost` tokens from `key` under `rate`, wherever the key is
    /// decided. Fails with the owner's or the local budget's refusal.
    pub async fn decide(&self, key: &[u8], cost: u64, rate: Rate) -> Result<NodeDecision, Refusal> {
        self.inner.decide(key, cost, rate).await
    }

    /// What the node has done since it started.
    pub fn stats(&self) -> NodeStats {
        let c = &self.inner.counters;
        let get = |a: &AtomicU64| a.load(Ordering::Relaxed);
        NodeStats {
            owned: get(&c.owned),
            forwarded: get(&c.forwarded),
            local: get(&c.local),
            timed_out: get(&c.timed_out),
            not_sent: get(&c.not_sent),
            not_owner: get(&c.not_owner),
            refused: get(&c.refused),
            charges_booked: get(&c.charges_booked),
            charges_restored: get(&c.charges_restored),
        }
    }

    /// The local budget's counters.
    pub fn fallback_stats(&self) -> FallbackStats {
        self.inner.fallback.stats()
    }

    /// The sealer's counters.
    pub fn wire_stats(&self) -> WireStats {
        self.inner.sealer.stats()
    }

    /// The forwarder's and responder's counters, or `None` once stopped.
    pub async fn forwarding_stats(&self) -> Option<(ForwardStats, ResponderStats)> {
        self.inner.forwarding.stats().await
    }

    /// Hands what the local budget granted to each key's owner, leaves
    /// the cluster, and stops. Charges are given up after forwarding's
    /// retries ([`ForwardConfig::give_up_after`]).
    pub async fn leave(mut self) {
        self.stop.notify_one();
        if let Some(observer) = self.observer.take() {
            let _ = observer.await;
        }
        let now = self.inner.owner.now_ns();
        let charges = self.inner.fallback.drain(now);
        let sends = charges.into_iter().map(|c| {
            let inner = self.inner.clone();
            async move { inner.send_charge(c).await }
        });
        for send in sends {
            send.await;
        }
        if let Some(membership) = self.membership.take() {
            membership.leave().await;
        }
        self.inner.forwarding.stop().await;
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        if let Some(observer) = &self.observer {
            observer.abort();
        }
    }
}

/// The census loop: on every membership change, and every `every` when
/// there is none.
async fn observe(
    inner: Arc<Inner>,
    mut members: watch::Receiver<Vec<Member>>,
    every: Duration,
    stop: Arc<Notify>,
) {
    let mut ticker = tokio::time::interval(every);
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut last_sweep = inner.owner.now_ns();
    loop {
        tokio::select! {
            _ = stop.notified() => return,
            changed = members.changed() => {
                if changed.is_err() {
                    return;
                }
            }
            _ = ticker.tick() => {}
        }
        let list = members.borrow_and_update().clone();
        inner.observe(&list).await;
        let now = inner.owner.now_ns();
        if now.saturating_sub(last_sweep) >= 1_000_000_000 {
            inner.fallback.sweep(now);
            last_sweep = now;
        }
    }
}

impl Inner {
    /// Takes the census from `members`, scales the owner, and rebuilds the
    /// ring if the remembered members or their addresses changed.
    async fn observe(&self, members: &[Member]) {
        let now = self.owner.now_ns();
        self.fallback.observe_swim(now, members);
        self.fallback.scale_owner(&self.owner.tables);
        let ids = self.fallback.ring_members();
        let old = self.owner.view();
        let mut addrs: HashMap<String, SocketAddr> = HashMap::with_capacity(ids.len());
        for id in &ids {
            let announced = members
                .iter()
                .find(|m| &m.id == id)
                .and_then(|m| m.meta.parse::<SocketAddr>().ok());
            // A member no longer listed keeps the address it last
            // announced while it stays on the ring.
            if let Some(a) = announced.or_else(|| old.addrs.get(id).copied()) {
                addrs.insert(id.clone(), a);
            }
        }
        if ids == old.members && addrs == old.addrs {
            return;
        }
        let ids = if ids.is_empty() {
            vec![self.owner.id.clone()]
        } else {
            ids
        };
        let ring = match Ring::new(&self.ring_cfg, ids.iter().map(|m| (m.as_str(), 1))) {
            Ok(ring) => ring,
            Err(e) => {
                tracing::warn!(error = %e, "cluster ring not rebuilt");
                return;
            }
        };
        let fingerprint = ring.fingerprint();
        let changed = fingerprint != old.ring.fingerprint();
        *self.owner.view.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(View {
            ring,
            members: ids,
            addrs,
        });
        if changed {
            self.forwarding.set_fingerprint(fingerprint).await;
        }
    }

    async fn decide(
        self: &Arc<Self>,
        key: &[u8],
        cost: u64,
        rate: Rate,
    ) -> Result<NodeDecision, Refusal> {
        if key.is_empty() || key.len() > MAX_KEY_LEN {
            bump(&self.counters.refused);
            return Err(Refusal::InvalidKey);
        }
        let item = Item {
            key: key.to_vec(),
            cost,
            rate,
        };
        let view = self.owner.view();
        let Some(owner) = view.ring.owner(key).map(str::to_owned) else {
            return self.local(&self.owner.id, &item);
        };
        if owner == self.owner.id {
            return match self.owner.tables.decide(&item.view(), self.owner.now_ns()) {
                Answer::Decided(decision) => {
                    bump(&self.counters.owned);
                    Ok(NodeDecision {
                        decision,
                        path: Path::Owned,
                    })
                }
                Answer::Refused(r) => {
                    bump(&self.counters.refused);
                    Err(r)
                }
            };
        }
        let Some(&to) = view.addrs.get(&owner) else {
            // A member that never announced a forwarding address.
            return self.local(&owner, &item);
        };
        drop(view);
        if self.fallback.route(&owner, self.owner.now_ns()) == Route::Local {
            return self.local(&owner, &item);
        }
        match self.forwarding.decide(to, item.clone()).await {
            Ok(answer) => {
                let now = self.owner.now_ns();
                for charge in self.fallback.reached(&owner, now) {
                    self.spawn_charge(charge);
                }
                match answer {
                    Answer::Decided(decision) => {
                        bump(&self.counters.forwarded);
                        Ok(NodeDecision {
                            decision,
                            path: Path::Forwarded,
                        })
                    }
                    Answer::Refused(Refusal::NotOwner) => {
                        bump(&self.counters.not_owner);
                        self.local(&owner, &item)
                    }
                    Answer::Refused(r) => {
                        bump(&self.counters.refused);
                        Err(r)
                    }
                }
            }
            Err(ForwardError::TimedOut) => {
                bump(&self.counters.timed_out);
                self.fallback.failed(&owner, self.owner.now_ns());
                self.local(&owner, &item)
            }
            Err(ForwardError::Refused(_) | ForwardError::Stopped) => {
                bump(&self.counters.not_sent);
                self.local(&owner, &item)
            }
        }
    }

    fn local(&self, owner: &str, item: &Item) -> Result<NodeDecision, Refusal> {
        match self
            .fallback
            .decide(owner, &item.key, item.cost, item.rate, self.owner.now_ns())
        {
            Ok(decision) => {
                bump(&self.counters.local);
                Ok(NodeDecision {
                    decision,
                    path: Path::Local,
                })
            }
            Err(r) => {
                bump(&self.counters.refused);
                Err(r)
            }
        }
    }

    /// Sends `charge` from a task of its own, so the request that found
    /// the owner back does not wait for it.
    fn spawn_charge(self: &Arc<Self>, charge: Charge) {
        let inner = self.clone();
        tokio::spawn(async move { inner.send_charge(charge).await });
    }

    async fn send_charge(&self, charge: Charge) {
        let to = self.owner.view().addrs.get(&*charge.owner).copied();
        let booked = match to {
            Some(to) => matches!(
                self.forwarding.charge(to, charge.item.clone()).await,
                Ok(Answer::Decided(_))
            ),
            None => false,
        };
        if booked {
            bump(&self.counters.charges_booked);
        } else {
            let _ = self.fallback.restore(&charge, self.owner.now_ns());
            bump(&self.counters.charges_restored);
        }
    }
}

#[cfg(test)]
mod tests;
