//! Rate limiting primitives for edgefront, ported from libpacer.
//!
//! Every decision takes `now_ns`, a monotonic timestamp in nanoseconds
//! chosen by the caller, so the library makes no hidden clock reads and
//! tests are exact.

#![forbid(unsafe_code)]

pub mod ban;
pub mod burst;
pub mod cidr;
pub mod class;
pub mod client_addr;
pub mod clock;
pub mod cluster;
pub mod config;
pub mod conn;
#[cfg(feature = "http")]
pub mod conn_quota;
pub mod cost;
pub mod descriptor;
pub mod gcra;
pub mod hotkey;
#[cfg(feature = "http")]
pub mod http;
pub mod key;
pub mod lint;
pub mod listener;
pub mod multi;
pub mod overload;
pub mod penalty;
pub mod policy;
pub mod rate;
pub mod record;
#[cfg(feature = "http")]
pub mod replay;
#[cfg(feature = "service")]
pub mod service;
pub mod shadow;
pub mod shape;
pub mod siphash;
pub mod slowloris;
pub mod stats;
pub mod table;
pub mod window;

pub use config::{
    ConnQuota, LimiterConfig, Lines, ListenerConfig, ListenerLines, LogLevel, MinRate, SourceMap,
    parse_pacerd, parse_pacerd_mapped,
};
pub use conn::{Admission, ClientKey, Counters, Permit, QuotaTable, Refusal, Stat};
pub use gcra::{Decision, Error, Gcra, Rate};
pub use lint::{Class, Lint, lint};
pub use rate::{Limiter, Plan, Quota, RateError, RateSpec};
pub use shape::{Bandwidth, Reserve, Shaper};
pub use siphash::KeyHash;
pub use slowloris::{Check, SlowCheck};
pub use table::{EntryState, FullPolicy, Table, TableConfig, TableStats};
pub use window::Window;
