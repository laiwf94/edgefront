//! The edgefront proxy: routing, request paths and forwarding headers, and
//! later balancing, health and the rest of the request path that steer used
//! to provide.
//!
//! This crate is being ported from `legacy/steer` one package at a time.
//! Each port keeps steer's behaviour exactly, so that `edgefront-difftest`
//! can diff every decision against the Go original before steer is deleted.

pub mod balancer;
pub mod discovery;
pub mod endpoint;
pub mod fakeupstream;
pub mod forwarded;
pub mod grpc;
pub mod health;
pub mod mirror;
pub mod outlier;
pub mod path;
pub mod protocol;
pub use edgefront_core::reqid;
pub mod retry;
pub mod route;
pub mod server;
pub mod shadow;
