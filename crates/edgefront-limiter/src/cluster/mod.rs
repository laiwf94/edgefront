//! Limits shared across a cluster with no external store.
//!
//! Every key has one owner node, and only the owner keeps the key's state,
//! so a limit of 1,000 a second is 1,000 across the cluster however many
//! nodes the requests arrive at. [`ring`] decides which node owns a key: a
//! consistent-hash ring with virtual nodes over the cluster's SWIM members
//! (edgefront-core's `cluster::swim`), which moves only the keys it must
//! when a member joins or leaves. [`forward`] carries decisions to their
//! owner in batches over UDP, with retries that never take tokens twice,
//! timeouts, and caps on what may be in flight. [`fallback`] decides keys
//! whose owner is out of reach from local budgets, each node's share of
//! the limit, and hands what they granted to the owner when it returns.
//! [`wire`] seals what nodes send each other with ChaCha20-Poly1305 under
//! rotating cluster keys, and refuses forged, replayed and misdirected
//! datagrams. [`node`] runs them together on two UDP sockets: a node
//! that joins the cluster and decides any key, wherever it is owned.

pub mod fallback;
pub mod forward;
#[cfg(feature = "cluster")]
pub mod node;
pub mod ring;
#[cfg(feature = "cluster")]
pub mod wire;

pub use fallback::{Fallback, FallbackConfig, Route};
#[cfg(feature = "cluster")]
pub use node::{Node, NodeConfig, NodeDecision, NodeError, NodeStats, Path};
pub use ring::{Ring, RingConfig, RingError};
#[cfg(feature = "cluster")]
pub use wire::{Key, Sealer, WireConfig};
