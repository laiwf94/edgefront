//! Limits shared across a cluster with no external store.
//!
//! Every key has one owner node, and only the owner keeps the key's state,
//! so a limit of 1,000 a second is 1,000 across the cluster however many
//! nodes the requests arrive at. [`ring`] decides which node owns a key: a
//! consistent-hash ring with virtual nodes over the cluster's SWIM members
//! (edgefront-core's `cluster::swim`), which moves only the keys it must
//! when a member joins or leaves. [`forward`] carries decisions to their
//! owner in batches over UDP, with retries that never take tokens twice,
//! timeouts, and caps on what may be in flight.

pub mod forward;
pub mod ring;

pub use ring::{Ring, RingConfig, RingError};
