//! Cluster limits measured on a five-node cluster in one process.
//!
//! Each node runs the whole of what a node runs to share limits:
//! edgefront-core's SWIM membership, the consistent-hash ring built from
//! the members its fallback remembers, a [`Forwarder`] and [`Responder`]
//! for decisions on keys other nodes own, sealed with the cluster key by a
//! [`Sealer`], the owner's [`RateTables`], and the [`Fallback`] that
//! decides locally while an owner is out of reach and charges the owner
//! when it is back. They talk over a simulated network on a virtual
//! clock: every datagram takes 100 to 300 microseconds, 0.5% are lost,
//! and a partition drops everything between its two sides.
//!
//! Requests arrive at every node as Poisson streams, each key's well over
//! its limit of 1,000 a second (burst 100), and the test counts what each
//! node allowed, second by second, at the moment the client got its
//! answer, beside what one limiter seeing every request as it arrived
//! allows. Under even and skewed load every key allows 990 to 1,010 a
//! second, within 10 of the one limiter. Split three nodes from two for
//! ten seconds, and once SWIM has noticed each side allows its share
//! (three fifths and two fifths); within two seconds of healing every key
//! is back to 990 to 1,010.
//!
//! The simulation is deterministic for a seed: frames are sent in a fixed
//! order and every latency and loss comes from the seed.

#![cfg(feature = "cluster")]

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use edgefront_core::cluster::swim::{Settings, State, Swim};
use edgefront_limiter::clock::Clock;
use edgefront_limiter::cluster::fallback::Charge;
use edgefront_limiter::cluster::forward::{
    Answer, ForwardConfig, Forwarder, Item, ItemRef, Outcome, RateTables, Refusal, Responder,
    ResponderConfig, Seal, Ticket, Transmit,
};
use edgefront_limiter::cluster::{
    Fallback, FallbackConfig, Key, Ring, RingConfig, Route, Sealer, WireConfig,
};
use edgefront_limiter::gcra::{Gcra, Rate};

const NODES: usize = 5;
const SEC_US: u64 = 1_000_000;
/// The step the simulation advances by: what each node's forwarder
/// gathers into one batch at most.
const STEP_US: u64 = 50;
/// SWIM runs until it has converged before any load arrives.
const WARMUP_US: u64 = 3 * SEC_US;
const LIMIT: u64 = 1_000;
const RATE: Rate = Rate::new(LIMIT, 1_000_000_000, 100);
const SWIM_KEY: &[u8] = b"the cluster's membership key, 32+ bytes";
const SECRET: &[u8] = b"the cluster's ring secret";
/// Where the sealers' wall clock starts: 2027-01-01.
const EPOCH_NS: u64 = 1_798_761_600_000_000_000;
/// Keys chosen so that every node but one owns at least one, and each
/// side of the partition below owns some.
const KEYS: [&str; 5] = ["tenant:a", "tenant:b", "tenant:c", "tenant:d", "tenant:e"];

fn swim_addr(i: usize) -> SocketAddr {
    SocketAddr::from(([10, 0, 0, i as u8 + 1], 7946))
}

fn limit_addr(i: usize) -> SocketAddr {
    SocketAddr::from(([10, 0, 0, i as u8 + 1], 7947))
}

fn node_of(a: SocketAddr) -> usize {
    match a {
        SocketAddr::V4(v4) => usize::from(v4.ip().octets()[3]) - 1,
        SocketAddr::V6(_) => unreachable!("the simulation is IPv4"),
    }
}

fn id(i: usize) -> String {
    format!("n{i}")
}

/// splitmix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// An exponential wait with mean `1 / per_us`, in microseconds.
    fn wait_us(&mut self, per_us: f64) -> f64 {
        -(1.0 - self.unit()).ln() / per_us
    }
}

/// The sealers' wall clock: the simulation's.
struct SimClock(Arc<AtomicU64>);

impl Clock for SimClock {
    fn now_ns(&self) -> u64 {
        EPOCH_NS + self.0.load(Ordering::Relaxed)
    }
}

/// What a forwarded ticket was for.
enum Pending {
    /// A client's request for `key`, owned by `owner`.
    Decide { key: usize, owner: usize },
    /// Tokens granted locally while the owner was out of reach.
    Charge(Charge),
}

struct Node {
    i: usize,
    swim: Swim,
    fallback: Fallback,
    tables: RateTables,
    ring_cfg: RingConfig,
    ring: Ring,
    ring_members: Vec<String>,
    forwarder: Forwarder,
    responder: Responder,
    sealer: Sealer,
    pending: HashMap<Ticket, Pending>,
    /// When the owner's tables first ran at less than the whole rate.
    scaled_at_us: Option<u64>,
    /// The owner's share as last set, and when it changed, in
    /// microseconds since the load started.
    share: (usize, usize),
    rescaled: Vec<(u64, (usize, usize))>,
}

enum Payload {
    Swim(Vec<u8>),
    Limit(Vec<u8>),
}

struct Datagram {
    from: usize,
    to: usize,
    payload: Payload,
}

/// What a run counts.
#[derive(Default)]
struct Counts {
    /// Allowed, per second since the load started, per key, per node.
    allowed: Vec<[[u64; NODES]; KEYS.len()]>,
    /// What one limiter seeing every request as it arrived allowed, per
    /// second, per key.
    reference: Vec<[u64; KEYS.len()]>,
    requests: u64,
    forwarded: u64,
    local: u64,
    owned: u64,
    timed_out: u64,
    refusals: HashMap<Refusal, u64>,
    charges: u64,
    restored: u64,
    sealed_refused: u64,
}

struct Partition {
    from_s: u64,
    until_s: u64,
    /// Each node's side.
    sides: [u8; NODES],
}

struct Scenario {
    /// Requests a second, per key, per node.
    load: [[f64; NODES]; KEYS.len()],
    seconds: u64,
    partition: Option<Partition>,
    seed: u64,
}

struct Sim {
    nodes: Vec<Node>,
    now_us: u64,
    clock: Arc<AtomicU64>,
    queue: BinaryHeap<Reverse<(u64, u64)>>,
    in_flight: HashMap<u64, Datagram>,
    seq: u64,
    rng: Rng,
    sides: Option<[u8; NODES]>,
    counts: Counts,
    reference: Vec<Gcra>,
}

impl Sim {
    fn new(seed: u64) -> Sim {
        let clock = Arc::new(AtomicU64::new(0));
        let key = Key {
            id: 1,
            secret: [0x5a; 32],
        };
        let ring_cfg = RingConfig::with_secret(SECRET);
        let nodes = (0..NODES)
            .map(|i| {
                let mut swim = Swim::new(
                    &id(i),
                    swim_addr(i),
                    "",
                    SWIM_KEY,
                    Settings::default(),
                    seed.wrapping_mul(31).wrapping_add(i as u64),
                );
                swim.join(&[swim_addr(0)]);
                let sealer = Sealer::with_clock(
                    WireConfig::new(limit_addr(i)),
                    key.clone(),
                    Arc::new(SimClock(clock.clone())),
                )
                .unwrap();
                Node {
                    i,
                    swim,
                    fallback: Fallback::new(FallbackConfig::default()).unwrap(),
                    tables: RateTables::new(16, 1024),
                    ring: Ring::new(&ring_cfg, [(id(i), 1)]).unwrap(),
                    ring_cfg: ring_cfg.clone(),
                    ring_members: vec![id(i)],
                    forwarder: Forwarder::new(ForwardConfig::default(), (i as u64) << 48).unwrap(),
                    responder: Responder::new(ResponderConfig::default()).unwrap(),
                    sealer,
                    pending: HashMap::new(),
                    scaled_at_us: None,
                    share: (1, 1),
                    rescaled: Vec::new(),
                }
            })
            .collect();
        Sim {
            nodes,
            now_us: 0,
            clock,
            queue: BinaryHeap::new(),
            in_flight: HashMap::new(),
            seq: 0,
            rng: Rng(seed),
            sides: None,
            counts: Counts::default(),
            reference: KEYS.iter().map(|_| Gcra::new(&RATE).unwrap()).collect(),
        }
    }

    fn now_ns(&self) -> u64 {
        self.now_us * 1_000
    }

    fn send(&mut self, from: usize, to: usize, payload: Payload) {
        if self.rng.unit() < 0.005 {
            return;
        }
        let at = self.now_us + 100 + self.rng.next() % 201;
        self.seq += 1;
        self.queue.push(Reverse((at, self.seq)));
        self.in_flight
            .insert(self.seq, Datagram { from, to, payload });
    }

    fn send_limit(&mut self, from: usize, mut out: Vec<Transmit>) {
        // The forwarder keeps its peers in a hash map: put its frames in
        // a fixed order, so that each run with a seed draws the same
        // latencies for the same frames.
        out.sort_by_key(|t| t.to);
        for t in out {
            let sealed = self.nodes[from]
                .sealer
                .seal(t.to, &t.frame)
                .expect("a frame seals");
            self.send(from, node_of(t.to), Payload::Limit(sealed));
        }
    }

    fn deliver(&mut self) {
        while let Some(&Reverse((at, seq))) = self.queue.peek() {
            if at > self.now_us {
                break;
            }
            self.queue.pop();
            let d = self.in_flight.remove(&seq).expect("datagram in flight");
            if let Some(sides) = self.sides
                && sides[d.from] != sides[d.to]
            {
                continue;
            }
            match d.payload {
                Payload::Swim(bytes) => {
                    let ms = self.now_us / 1_000;
                    let out = self.nodes[d.to]
                        .swim
                        .receive(ms, swim_addr(d.from), &bytes)
                        .expect("swim datagrams are genuine");
                    for o in out {
                        self.send(d.to, node_of(o.to), Payload::Swim(o.bytes));
                    }
                }
                Payload::Limit(sealed) => {
                    let Some(frame) = self.nodes[d.to].sealer.open(limit_addr(d.from), &sealed)
                    else {
                        self.counts.sealed_refused += 1;
                        continue;
                    };
                    self.limit_frame(d.from, d.to, &frame);
                }
            }
        }
    }

    /// A forwarding frame at node `to`: a batch to decide, or replies.
    fn limit_frame(&mut self, from: usize, to: usize, frame: &[u8]) {
        let now_ns = self.now_ns();
        let now_us = self.now_us;
        let node = &mut self.nodes[to];
        let me = id(to);
        let (ring, tables) = (&node.ring, &node.tables);
        let decide = |item: &ItemRef<'_>| -> Answer {
            if ring.owner(item.key) != Some(me.as_str()) {
                return Answer::Refused(Refusal::NotOwner);
            }
            tables.decide(item, now_ns)
        };
        if let Ok(reply) = node
            .responder
            .handle(now_us, limit_addr(from), frame, decide)
        {
            let reply = reply.to_vec();
            self.send_limit(
                to,
                vec![Transmit {
                    to: limit_addr(from),
                    frame: reply,
                }],
            );
            return;
        }
        let done = self.nodes[to]
            .forwarder
            .receive(limit_addr(from), frame)
            .expect("replies are well formed");
        for c in done {
            self.complete(to, c.ticket, c.outcome);
        }
    }

    /// The second since the load started, with room to count it.
    fn second(&mut self) -> usize {
        let sec = ((self.now_us - WARMUP_US) / SEC_US) as usize;
        if self.counts.allowed.len() <= sec {
            self.counts
                .allowed
                .resize(sec + 1, [[0; NODES]; KEYS.len()]);
            self.counts.reference.resize(sec + 1, [0; KEYS.len()]);
        }
        sec
    }

    fn count(&mut self, node: usize, key: usize, allowed: bool) {
        if !allowed || self.now_us < WARMUP_US {
            return;
        }
        let sec = self.second();
        self.counts.allowed[sec][key][node] += 1;
    }

    /// Decides a client's request locally, from node `at`'s share.
    fn decide_locally(&mut self, at: usize, key: usize, owner: usize) {
        self.counts.local += 1;
        let now_ns = self.now_ns();
        let d = self.nodes[at]
            .fallback
            .decide(&id(owner), KEYS[key].as_bytes(), 1, RATE, now_ns)
            .expect("a local budget decides");
        self.count(at, key, d.allowed);
    }

    fn complete(&mut self, at: usize, ticket: Ticket, outcome: Outcome) {
        let now_ns = self.now_ns();
        let pending = self.nodes[at]
            .pending
            .remove(&ticket)
            .expect("a ticket this node submitted");
        match (pending, outcome) {
            (Pending::Decide { key, owner }, Outcome::Answered(answer)) => {
                let mut charges = self.nodes[at].fallback.reached(&id(owner), now_ns);
                charges.sort_by(|a, b| a.item.key.cmp(&b.item.key));
                for c in charges {
                    self.charge(at, owner, c);
                }
                match answer {
                    Answer::Decided(d) => self.count(at, key, d.allowed),
                    Answer::Refused(r) => *self.counts.refusals.entry(r).or_default() += 1,
                }
            }
            (Pending::Decide { key, owner }, Outcome::TimedOut) => {
                self.counts.timed_out += 1;
                self.nodes[at].fallback.failed(&id(owner), now_ns);
                self.decide_locally(at, key, owner);
            }
            (Pending::Charge(_), Outcome::Answered(Answer::Decided(_))) => {}
            (Pending::Charge(_), Outcome::Answered(Answer::Refused(r))) => {
                *self.counts.refusals.entry(r).or_default() += 1;
            }
            (Pending::Charge(c), Outcome::TimedOut) => {
                self.counts.restored += 1;
                self.nodes[at]
                    .fallback
                    .restore(&c, now_ns)
                    .expect("room to restore a charge");
            }
        }
    }

    fn charge(&mut self, at: usize, owner: usize, c: Charge) {
        self.counts.charges += 1;
        let ticket = self.nodes[at]
            .forwarder
            .submit_charge(limit_addr(owner), c.item.clone())
            .expect("room for a charge");
        self.nodes[at].pending.insert(ticket, Pending::Charge(c));
    }

    /// A client's request for `key` arriving at node `at`.
    fn request(&mut self, at: usize, key: usize) {
        self.counts.requests += 1;
        let now_ns = self.now_ns();
        if self.reference[key].take(now_ns, 1).unwrap().allowed {
            let sec = self.second();
            self.counts.reference[sec][key] += 1;
        }
        let node = &self.nodes[at];
        let owner = node
            .ring
            .owner(KEYS[key].as_bytes())
            .map(|o| o[1..].parse::<usize>().unwrap())
            .expect("a ring with members");
        if owner == at {
            self.counts.owned += 1;
            let item = Item {
                key: KEYS[key].as_bytes().to_vec(),
                cost: 1,
                rate: RATE,
            };
            let answer = node.tables.decide(&item.view(), now_ns);
            let Answer::Decided(d) = answer else {
                panic!("the owner refused its own key: {answer:?}");
            };
            self.count(at, key, d.allowed);
            return;
        }
        match node.fallback.route(&id(owner), now_ns) {
            Route::Local => self.decide_locally(at, key, owner),
            Route::Forward | Route::Probe => {
                let item = Item {
                    key: KEYS[key].as_bytes().to_vec(),
                    cost: 1,
                    rate: RATE,
                };
                match self.nodes[at].forwarder.submit(limit_addr(owner), item) {
                    Ok(ticket) => {
                        self.counts.forwarded += 1;
                        self.nodes[at]
                            .pending
                            .insert(ticket, Pending::Decide { key, owner });
                    }
                    Err(_) => self.decide_locally(at, key, owner),
                }
            }
        }
    }

    /// SWIM's tick, and what each node takes from its membership: the
    /// census its shares are divided by, the owner's share, and the ring.
    fn membership(&mut self) {
        let (ms, now_ns, now_us) = (self.now_us / 1_000, self.now_ns(), self.now_us);
        for i in 0..NODES {
            let out = self.nodes[i].swim.tick(ms);
            for o in out {
                self.send(i, node_of(o.to), Payload::Swim(o.bytes));
            }
            let node = &mut self.nodes[i];
            node.fallback.observe_swim(now_ns, &node.swim.alive());
            node.fallback.scale_owner(&node.tables);
            let (num, den) = node.tables.share();
            let whole = |(n, d): (usize, usize)| if n >= d { (1, 1) } else { (n, d) };
            if whole((num, den)) != node.share {
                node.share = whole((num, den));
                if now_us > WARMUP_US {
                    node.rescaled.push((now_us - WARMUP_US, node.share));
                }
            }
            if num < den && node.scaled_at_us.is_none() {
                node.scaled_at_us = Some(now_us);
            }
            let members = node.fallback.ring_members();
            if members != node.ring_members {
                node.ring = Ring::new(&node.ring_cfg, members.iter().map(|m| (m.as_str(), 1)))
                    .expect("a ring of the members");
                node.ring_members = members;
                node.forwarder.set_fingerprint(node.ring.fingerprint());
                node.responder.set_fingerprint(node.ring.fingerprint());
            }
        }
    }

    fn forward(&mut self) {
        for i in 0..NODES {
            let (resend, done) = self.nodes[i].forwarder.poll(self.now_us);
            self.send_limit(i, resend);
            for c in done {
                self.complete(i, c.ticket, c.outcome);
            }
            let out = self.nodes[i].forwarder.flush(self.now_us);
            self.send_limit(i, out);
        }
    }
}

/// Runs `s` and returns the counts, with the simulation for its nodes'
/// state.
fn run(s: &Scenario) -> Sim {
    let mut sim = Sim::new(s.seed);
    let total: f64 = s.load.iter().flatten().sum::<f64>() / SEC_US as f64;
    let streams: Vec<(usize, usize, f64)> = s
        .load
        .iter()
        .enumerate()
        .flat_map(|(k, row)| row.iter().enumerate().map(move |(n, r)| (k, n, *r)))
        .filter(|(_, _, r)| *r > 0.0)
        .collect();
    let end_us = WARMUP_US + s.seconds * SEC_US;
    let mut next_request = WARMUP_US as f64 + sim.rng.wait_us(total);
    while sim.now_us < end_us {
        sim.now_us += STEP_US;
        sim.clock.store(sim.now_ns(), Ordering::Relaxed);
        if let Some(p) = &s.partition {
            let at = sim.now_us.saturating_sub(WARMUP_US);
            let split =
                (p.from_s * SEC_US..p.until_s * SEC_US).contains(&at) && sim.now_us > WARMUP_US;
            sim.sides = split.then_some(p.sides);
        }
        sim.deliver();
        if sim.now_us.is_multiple_of(5_000) {
            sim.membership();
        }
        if sim.now_us == WARMUP_US {
            for n in &sim.nodes {
                assert_eq!(n.ring_members.len(), NODES, "SWIM converged: {:?}", n.ring);
            }
            sim.counts = Counts::default();
        }
        while next_request <= sim.now_us as f64 {
            let mut pick = sim.rng.unit() * total * SEC_US as f64;
            let (key, node) = streams
                .iter()
                .find(|(_, _, r)| {
                    pick -= r;
                    pick < 0.0
                })
                .map_or((streams[0].0, streams[0].1), |(k, n, _)| (*k, *n));
            sim.request(node, key);
            next_request += sim.rng.wait_us(total);
        }
        sim.forward();
    }
    sim
}

/// The owner of each key, from node 0's ring.
fn owners(sim: &Sim) -> Vec<usize> {
    KEYS.iter()
        .map(|k| {
            sim.nodes[0].ring.owner(k.as_bytes()).unwrap()[1..]
                .parse()
                .unwrap()
        })
        .collect()
}

fn per_key(sim: &Sim, sec: usize, key: usize) -> u64 {
    sim.counts.allowed[sec][key].iter().sum()
}

fn report(name: &str, sim: &Sim) {
    let c = &sim.counts;
    println!(
        "{name}: {} requests: {} owned, {} forwarded, {} local; {} timed out, {} charges, {} restored",
        c.requests, c.owned, c.forwarded, c.local, c.timed_out, c.charges, c.restored
    );
    let (batches, decisions): (u64, u64) = sim.nodes.iter().fold((0, 0), |(b, d), n| {
        let s = n.responder.stats();
        (b + s.batches, d + s.decisions)
    });
    println!(
        "{name}: owners {:?}; {batches} batches answered, {:.1} decisions each",
        owners(sim),
        decisions as f64 / batches.max(1) as f64
    );
    for (sec, row) in c.allowed.iter().enumerate() {
        let keys: Vec<u64> = row.iter().map(|k| k.iter().sum()).collect();
        println!("{name}: second {sec}: allowed per key {keys:?}");
    }
}

/// The checks every run passes: genuine traffic always opened, the rings
/// always agreed, and no owner refused anything.
fn healthy(sim: &Sim) {
    assert_eq!(sim.counts.sealed_refused, 0, "sealed datagrams refused");
    assert!(
        sim.counts.refusals.is_empty(),
        "refused: {:?}",
        sim.counts.refusals
    );
}

/// Every key allows 990 to 1,010 in each of `secs`.
fn accurate(sim: &Sim, secs: std::ops::Range<usize>, name: &str) {
    for sec in secs {
        for (key, k) in KEYS.iter().enumerate() {
            let n = per_key(sim, sec, key);
            assert!(
                (990..=1010).contains(&n),
                "{name}: second {sec}, {k}: allowed {n}"
            );
        }
    }
}

/// Every key allows within 1% of the limit of what one limiter seeing
/// every request as it arrived allows, in each of `secs` and over them
/// all.
fn as_one_limiter(sim: &Sim, secs: std::ops::Range<usize>, name: &str) {
    for (key, k) in KEYS.iter().enumerate() {
        let (mut cluster, mut one) = (0i64, 0i64);
        for sec in secs.clone() {
            let (c, o) = (
                per_key(sim, sec, key) as i64,
                sim.counts.reference[sec][key] as i64,
            );
            assert!(
                (c - o).abs() <= LIMIT as i64 / 100,
                "{name}: second {sec}, {k}: the cluster allowed {c}, one limiter {o}"
            );
            (cluster, one) = (cluster + c, one + o);
        }
        // Over the whole run they differ only by the answers in flight at
        // the end and the latency's shift of the window: a few tokens.
        assert!(
            (cluster - one).abs() <= 10,
            "{name}, {k}: the cluster allowed {cluster}, one limiter {one}"
        );
    }
}

#[test]
fn the_keys_spread_over_the_cluster() {
    let sim = run(&Scenario {
        load: [[0.0; NODES]; KEYS.len()],
        seconds: 0,
        partition: None,
        seed: 1,
    });
    let owners = owners(&sim);
    let mut distinct = owners.clone();
    distinct.sort_unstable();
    distinct.dedup();
    assert!(distinct.len() >= 3, "owners {owners:?}");
    // Each side of the partition below owns a key.
    assert!(owners.iter().any(|&o| o < 3) && owners.iter().any(|&o| o >= 3));
    // Every node's ring agrees.
    for n in &sim.nodes {
        assert_eq!(n.ring.fingerprint(), sim.nodes[0].ring.fingerprint());
    }
}

/// Every node gets 400 requests a second for every key: twice the limit
/// in all.
#[test]
fn even_load_allows_the_limit_to_within_one_percent() {
    let sim = run(&Scenario {
        load: [[400.0; NODES]; KEYS.len()],
        seconds: 8,
        partition: None,
        seed: 2,
    });
    report("even", &sim);
    healthy(&sim);
    // The first second also holds the burst.
    for (key, k) in KEYS.iter().enumerate() {
        let n = per_key(&sim, 0, key);
        assert!((1_090..=1_110).contains(&n), "{k}: first second {n}");
    }
    accurate(&sim, 1..8, "even");
    as_one_limiter(&sim, 0..8, "even");
    assert_eq!(sim.counts.local, 0, "nothing was decided locally");
}

/// Load skewed by key and by node: one hot key at five times its limit,
/// the coolest at one and a half times, and each key's traffic mostly at
/// one node, a different one for each key, with some nodes sending a
/// trickle. (A key only just over its limit is not always over it: its
/// bucket refills between bursts of arrivals, and one limiter allows more
/// than 1,010 in some seconds too.)
#[test]
fn skewed_load_allows_the_limit_to_within_one_percent() {
    let demand = [5_000.0, 2_500.0, 2_000.0, 1_600.0, 1_500.0];
    let split = [0.62, 0.2, 0.1, 0.06, 0.02];
    let mut load = [[0.0; NODES]; KEYS.len()];
    for (k, row) in load.iter_mut().enumerate() {
        for (n, r) in row.iter_mut().enumerate() {
            *r = demand[k] * split[(n + NODES - k) % NODES];
        }
    }
    let sim = run(&Scenario {
        load,
        seconds: 8,
        partition: None,
        seed: 3,
    });
    report("skewed", &sim);
    healthy(&sim);
    accurate(&sim, 1..8, "skewed");
    as_one_limiter(&sim, 0..8, "skewed");
    // The nodes each key's traffic mostly came to allowed most of it.
    for k in 0..KEYS.len() {
        let hot: u64 = (1..8).map(|s| sim.counts.allowed[s][k][k]).sum();
        let all: u64 = (1..8).map(|s| per_key(&sim, s, k)).sum();
        assert!(hot * 2 > all, "{}: {hot} of {all}", KEYS[k]);
    }
}

/// Even load; {n0, n1, n2} lose {n3, n4} from second 4 to second 14.
#[test]
fn a_partition_holds_each_side_to_its_share_and_heals_within_two_seconds() {
    let (from_s, until_s) = (4u64, 14u64);
    let sides = [0, 0, 0, 1, 1];
    let sim = run(&Scenario {
        load: [[400.0; NODES]; KEYS.len()],
        seconds: 20,
        partition: Some(Partition {
            from_s,
            until_s,
            sides,
        }),
        seed: 4,
    });
    report("partition", &sim);
    for n in &sim.nodes {
        println!("partition: n{} owner shares {:?}", n.i, n.rescaled);
    }
    healthy(&sim);
    let side = |sec: usize, key: usize, s: u8| -> u64 {
        (0..NODES)
            .filter(|&n| sides[n] == s)
            .map(|n| sim.counts.allowed[sec][key][n])
            .sum()
    };
    for sec in 0..20 {
        let near: Vec<u64> = (0..KEYS.len()).map(|k| side(sec, k, 0)).collect();
        let far: Vec<u64> = (0..KEYS.len()).map(|k| side(sec, k, 1)).collect();
        println!("partition: second {sec}: near {near:?} far {far:?}");
    }
    // Every owner held its keys to its side's share within a second and
    // a half of the split: SWIM suspected the far side.
    let start_us = WARMUP_US + from_s * SEC_US;
    for n in &sim.nodes {
        let at = n.scaled_at_us.expect("every owner scaled its tables");
        let took = at - start_us;
        println!(
            "partition: n{} ran at its side's share after {} ms",
            n.i,
            took / 1_000
        );
        assert!(took <= 1_500_000, "n{}: {} ms", n.i, took / 1_000);
        let (num, den) = n.tables.share();
        assert!(num >= den, "n{} back to the whole rate: {num}/{den}", n.i);
    }
    accurate(&sim, 1..from_s as usize, "before");
    // Once SWIM has noticed, each side allows its share and no more: three
    // fifths of the limit near, two fifths far. A second may go over by 1%
    // and one member's share of the burst (20): with 0.5% of datagrams
    // lost SWIM now and then suspects a member on the same side for a few
    // milliseconds, its owners scale down to the members left, and
    // scaling back up gives that member's share of the burst back. Such a
    // suspicion only ever lowers what a side allows meanwhile, so over the
    // partition each side allows its share to within 3% under and 0.5%
    // over.
    let steady = from_s as usize + 2..until_s as usize;
    let seconds = steady.len() as u64;
    for (key, name) in KEYS.iter().enumerate() {
        for (s, share) in [(0, LIMIT * 3 / 5), (1, LIMIT * 2 / 5)] {
            for sec in steady.clone() {
                let n = side(sec, key, s);
                assert!(
                    n <= share + share / 100 + RATE.burst / 5,
                    "second {sec}, {}, side {s}: {n} of {share}",
                    name
                );
            }
            let all: u64 = steady.clone().map(|sec| side(sec, key, s)).sum();
            assert!(
                all * 1000 <= share * seconds * 1005 && all * 100 >= share * seconds * 97,
                "{}, side {s}: {all} in {seconds} s, a share of {share}",
                name
            );
        }
    }
    // Until it has, the side of a key's owner allows the whole limit and
    // the other side its share as well, for at most the 1.5 s checked
    // above; the local budgets start full, with their share of the burst.
    for sec in from_s as usize..from_s as usize + 2 {
        for (key, name) in KEYS.iter().enumerate() {
            let n = per_key(&sim, sec, key);
            assert!(
                n <= LIMIT + LIMIT * 3 / 5 * 3 / 2 + RATE.burst * 3 / 5,
                "second {sec}, {}: {n}",
                name
            );
        }
    }
    // After healing: the owners go back to the whole rate, and with it
    // the whole burst, as SWIM sees the far side alive again; the charges
    // book what the other side granted meanwhile. No second allows more
    // than one limiter could (the limit and its burst), and within two
    // seconds every key is back to the limit.
    for sec in until_s as usize..until_s as usize + 2 {
        for (key, name) in KEYS.iter().enumerate() {
            let n = per_key(&sim, sec, key);
            assert!(n <= LIMIT + RATE.burst, "second {sec}, {}: {n}", name);
        }
    }
    accurate(&sim, until_s as usize + 2..20, "healed");
    assert!(sim.counts.charges > 0 && sim.counts.timed_out > 0);
    for n in &sim.nodes {
        assert_eq!(
            n.swim.members().filter(|m| m.state != State::Alive).count(),
            0
        );
        for o in 0..NODES {
            assert!(
                !n.fallback.is_down(&id(o)),
                "n{} still holds n{o} down",
                n.i
            );
        }
    }
}
