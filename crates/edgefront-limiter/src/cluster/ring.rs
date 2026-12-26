//! Which node owns a key: consistent hashing (Karger et al., 1997) with
//! virtual nodes over the cluster's members.
//!
//! Each node is placed on a 64-bit hash circle at `vnodes × weight`
//! points, and a key belongs to the node at the first point at or after
//! the key's own hash, going round. Virtual nodes even out the arcs, so
//! with the default 160 a node's share of the circle stays close to its
//! weight's share. When a node joins, the only keys that move are the ones
//! that land on its new points, and they move to it; when a node leaves,
//! only its own keys move, each to the next node round the circle. Every
//! other key keeps its owner, so a membership change loses the state of
//! one node's keys at most.
//!
//! Placement hashes with SipHash-1-3 under the ring's seed. Every node must
//! build its ring with the same seed and members to agree on owners:
//! [`Ring::fingerprint`] summarises both, so nodes can tell cheaply whether
//! their views agree. [`RingConfig::with_secret`] derives the seed from the
//! cluster's shared secret, so someone outside the cluster cannot compute
//! which keys land on which node and aim a flood of keys at one of them.

use std::fmt;

use crate::siphash::{KEY_LEN, siphash13};

/// Virtual nodes per unit of weight unless configured otherwise.
pub const DEFAULT_VNODES: u32 = 160;
/// Most virtual nodes per unit of weight.
pub const MAX_VNODES: u32 = 1024;
/// Largest weight one node may have.
pub const MAX_WEIGHT: u32 = 64;
/// Longest node id in bytes.
pub const MAX_ID_LEN: usize = 255;
/// Most points on one ring: 1,024 nodes at the default 160 virtual nodes
/// and weight 1 fit with room to spare. About 16 bytes each.
pub const MAX_POINTS: usize = 1 << 20;

/// The seed rings use when none is configured. Every node of a cluster must
/// use the same seed; this one is public, so prefer
/// [`RingConfig::with_secret`] where keys come from clients.
const DEFAULT_SEED: [u8; KEY_LEN] = *b"edgefront ring 1";
/// Keys for deriving a seed from a secret, one per half.
const DERIVE_LO: [u8; KEY_LEN] = *b"ring seed, lo 64";
const DERIVE_HI: [u8; KEY_LEN] = *b"ring seed, hi 64";

/// How a ring places nodes.
#[derive(Clone, PartialEq, Eq)]
pub struct RingConfig {
    /// Virtual nodes per unit of weight, 1 to [`MAX_VNODES`].
    pub vnodes: u32,
    /// The placement hash's key.
    pub seed: [u8; KEY_LEN],
}

impl Default for RingConfig {
    fn default() -> Self {
        RingConfig {
            vnodes: DEFAULT_VNODES,
            seed: DEFAULT_SEED,
        }
    }
}

impl fmt::Debug for RingConfig {
    // The seed may come from the cluster's secret, so it is not printed.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RingConfig")
            .field("vnodes", &self.vnodes)
            .finish_non_exhaustive()
    }
}

impl RingConfig {
    /// The default virtual nodes with a seed derived from the cluster's
    /// shared `secret`: nodes with the same secret place keys alike, and
    /// nobody without it can tell where a key lands.
    pub fn with_secret(secret: &[u8]) -> Self {
        let mut seed = [0u8; KEY_LEN];
        seed[..8].copy_from_slice(&siphash13(&DERIVE_LO, secret).to_le_bytes());
        seed[8..].copy_from_slice(&siphash13(&DERIVE_HI, secret).to_le_bytes());
        RingConfig {
            vnodes: DEFAULT_VNODES,
            seed,
        }
    }
}

/// Why a ring could not be built.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RingError {
    /// `vnodes` is 0 or above [`MAX_VNODES`].
    Vnodes(u32),
    /// A node id is empty.
    EmptyId,
    /// A node id is longer than [`MAX_ID_LEN`] bytes.
    IdTooLong(String),
    /// Two nodes share an id.
    DuplicateId(String),
    /// A node's weight is 0 or above [`MAX_WEIGHT`].
    Weight { id: String, weight: u32 },
    /// The nodes need more than [`MAX_POINTS`] points.
    TooManyPoints(usize),
}

impl fmt::Display for RingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RingError::Vnodes(v) => {
                write!(f, "vnodes is {v}; it must be between 1 and {MAX_VNODES}")
            }
            RingError::EmptyId => f.write_str("a node id is empty"),
            RingError::IdTooLong(id) => write!(
                f,
                "node id {:?}... is {} bytes; the most is {MAX_ID_LEN}",
                id.chars().take(16).collect::<String>(),
                id.len()
            ),
            RingError::DuplicateId(id) => write!(f, "node id {id:?} appears twice"),
            RingError::Weight { id, weight } => write!(
                f,
                "node {id:?} has weight {weight}; it must be between 1 and {MAX_WEIGHT}"
            ),
            RingError::TooManyPoints(n) => write!(
                f,
                "the nodes need {n} points on the ring; the most is {MAX_POINTS}"
            ),
        }
    }
}

impl std::error::Error for RingError {}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Node {
    id: String,
    weight: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Point {
    hash: u64,
    /// Index into `nodes`, which are sorted by id, so ties between equal
    /// hashes break the same way on every node.
    node: u32,
}

/// A consistent-hash ring: the owner of every key for one membership.
///
/// A ring is immutable; build a new one when the membership changes, and
/// compare [`Ring::fingerprint`]s to tell whether it did.
#[derive(Clone)]
pub struct Ring {
    seed: [u8; KEY_LEN],
    vnodes: u32,
    /// Sorted by id.
    nodes: Vec<Node>,
    /// Sorted by hash, then node.
    points: Vec<Point>,
    fingerprint: u64,
}

impl fmt::Debug for Ring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ring")
            .field("vnodes", &self.vnodes)
            .field("nodes", &self.nodes)
            .field("points", &self.points.len())
            .field("fingerprint", &format_args!("{:016x}", self.fingerprint))
            .finish()
    }
}

impl Ring {
    /// A ring of `nodes`, each an id and a weight. The order the nodes come
    /// in does not matter.
    pub fn new<I, S>(config: &RingConfig, nodes: I) -> Result<Ring, RingError>
    where
        I: IntoIterator<Item = (S, u32)>,
        S: Into<String>,
    {
        if config.vnodes == 0 || config.vnodes > MAX_VNODES {
            return Err(RingError::Vnodes(config.vnodes));
        }
        let mut nodes: Vec<Node> = nodes
            .into_iter()
            .map(|(id, weight)| Node {
                id: id.into(),
                weight,
            })
            .collect();
        let mut total = 0usize;
        for n in &nodes {
            if n.id.is_empty() {
                return Err(RingError::EmptyId);
            }
            if n.id.len() > MAX_ID_LEN {
                return Err(RingError::IdTooLong(n.id.clone()));
            }
            if n.weight == 0 || n.weight > MAX_WEIGHT {
                return Err(RingError::Weight {
                    id: n.id.clone(),
                    weight: n.weight,
                });
            }
            total += (config.vnodes * n.weight) as usize;
        }
        if total > MAX_POINTS {
            return Err(RingError::TooManyPoints(total));
        }
        nodes.sort_unstable_by(|a, b| a.id.cmp(&b.id));
        if let Some(w) = nodes.windows(2).find(|w| w[0].id == w[1].id) {
            return Err(RingError::DuplicateId(w[0].id.clone()));
        }

        let mut points = Vec::with_capacity(total);
        let mut buf = Vec::with_capacity(2 + MAX_ID_LEN + 4);
        for (i, n) in nodes.iter().enumerate() {
            for v in 0..config.vnodes * n.weight {
                buf.clear();
                buf.extend_from_slice(&(n.id.len() as u16).to_le_bytes());
                buf.extend_from_slice(n.id.as_bytes());
                buf.extend_from_slice(&v.to_le_bytes());
                points.push(Point {
                    hash: siphash13(&config.seed, &buf),
                    node: i as u32,
                });
            }
        }
        points.sort_unstable();

        let fingerprint = fingerprint(config, &nodes);
        Ok(Ring {
            seed: config.seed,
            vnodes: config.vnodes,
            nodes,
            points,
            fingerprint,
        })
    }

    /// A ring of the members SWIM believes alive, suspects included (they
    /// keep their keys until confirmed dead, as SWIM keeps them in the
    /// membership), each with weight 1. Pass the membership's list, which
    /// has this node in it.
    #[cfg(feature = "cluster")]
    pub fn from_members(
        config: &RingConfig,
        members: &[edgefront_core::cluster::swim::Member],
    ) -> Result<Ring, RingError> {
        use edgefront_core::cluster::swim::State;
        Ring::new(
            config,
            members
                .iter()
                .filter(|m| m.state != State::Dead)
                .map(|m| (m.id.as_str(), 1)),
        )
    }

    /// How many nodes are on the ring.
    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    /// Whether the ring has no nodes, so no key has an owner.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The nodes' ids, sorted.
    pub fn nodes(&self) -> impl ExactSizeIterator<Item = &str> {
        self.nodes.iter().map(|n| n.id.as_str())
    }

    /// Whether node `id` is on the ring.
    pub fn contains(&self, id: &str) -> bool {
        self.index_of(id).is_some()
    }

    /// Node `id`'s weight, if it is on the ring.
    pub fn weight(&self, id: &str) -> Option<u32> {
        self.index_of(id).map(|i| self.nodes[i].weight)
    }

    /// Virtual nodes per unit of weight.
    pub fn vnodes(&self) -> u32 {
        self.vnodes
    }

    /// A 64-bit summary of the seed, the virtual node count and every
    /// node's id and weight. Two rings with the same fingerprint place
    /// every key alike (barring a 64-bit collision), so nodes exchange it
    /// to check that they agree on owners.
    pub fn fingerprint(&self) -> u64 {
        self.fingerprint
    }

    /// The hash `key` is placed by on this ring.
    #[inline]
    pub fn key_hash(&self, key: &[u8]) -> u64 {
        siphash13(&self.seed, key)
    }

    /// The node that owns `key`, or `None` on an empty ring.
    #[inline]
    pub fn owner(&self, key: &[u8]) -> Option<&str> {
        self.owner_of_hash(self.key_hash(key))
    }

    /// The node that owns a key whose [`Ring::key_hash`] is `hash`.
    #[inline]
    pub fn owner_of_hash(&self, hash: u64) -> Option<&str> {
        let i = self.first_point(hash)?;
        Some(&self.nodes[self.points[i].node as usize].id)
    }

    /// Up to `n` distinct nodes for `key`, its owner first, then the nodes
    /// that would own it next, in the order they would take it over if the
    /// ones before them left.
    pub fn owners(&self, key: &[u8], n: usize) -> Vec<&str> {
        let n = n.min(self.nodes.len());
        let mut out: Vec<&str> = Vec::with_capacity(n);
        let Some(start) = self.first_point(self.key_hash(key)) else {
            return out;
        };
        let mut seen = vec![false; self.nodes.len()];
        for k in 0..self.points.len() {
            if out.len() == n {
                break;
            }
            let p = self.points[(start + k) % self.points.len()];
            if !std::mem::replace(&mut seen[p.node as usize], true) {
                out.push(&self.nodes[p.node as usize].id);
            }
        }
        out
    }

    /// Each node's share of the hash circle, which is the share of keys it
    /// owns when keys hash evenly. The shares add up to 1.
    pub fn shares(&self) -> Vec<(&str, f64)> {
        let mut arcs = vec![0u128; self.nodes.len()];
        let n = self.points.len();
        for i in 0..n {
            let prev = self.points[(i + n - 1) % n].hash;
            let cur = self.points[i].hash;
            // The arc (prev, cur] belongs to cur's node. A lone point's arc
            // is the whole circle.
            let arc = match cur.wrapping_sub(prev) {
                0 if n == 1 => 1u128 << 64,
                d => d as u128,
            };
            arcs[self.points[i].node as usize] += arc;
        }
        let circle = (1u128 << 64) as f64;
        self.nodes
            .iter()
            .zip(arcs)
            .map(|(node, arc)| (node.id.as_str(), arc as f64 / circle))
            .collect()
    }

    fn index_of(&self, id: &str) -> Option<usize> {
        self.nodes.binary_search_by(|n| n.id.as_str().cmp(id)).ok()
    }

    fn first_point(&self, hash: u64) -> Option<usize> {
        if self.points.is_empty() {
            return None;
        }
        let i = self.points.partition_point(|p| p.hash < hash);
        Some(if i == self.points.len() { 0 } else { i })
    }
}

fn fingerprint(config: &RingConfig, nodes: &[Node]) -> u64 {
    let mut buf = Vec::with_capacity(4 + nodes.len() * 24);
    buf.extend_from_slice(&config.vnodes.to_le_bytes());
    for n in nodes {
        buf.extend_from_slice(&(n.id.len() as u16).to_le_bytes());
        buf.extend_from_slice(n.id.as_bytes());
        buf.extend_from_slice(&n.weight.to_le_bytes());
    }
    siphash13(&config.seed, &buf)
}

#[cfg(test)]
mod tests;
