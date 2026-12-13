//! The image pipeline: a request for a cached image may ask for a width, a
//! height, a fit, a quality and an output format, and the cache answers with
//! that variant of the source, transformed once and then cached under its
//! own key.
//!
//! [`options`] reads and validates what a request asks for, from its query
//! parameters and client hint headers. [`pipeline`] decodes and resizes
//! the source on a bounded worker pool, within a CPU and pixel budget, and
//! [`encode`] writes the result as AVIF, WebP or JPEG, the one the client's
//! `Accept` prefers unless the request names one. [`key`] names the key each
//! output is cached under, once per distinct output, and the tag that lets a
//! purge of the source remove every output made from it, and [`metrics`]
//! counts the transforms made and refused for the server's `/metrics`.
//! [`serve`] is what a server sets up for the cache layer to answer image
//! requests with variants ([`crate::layer`]'s image path).

#[cfg(feature = "images")]
pub mod encode;
pub mod key;
pub mod metrics;
pub mod options;
#[cfg(feature = "images")]
pub mod pipeline;
#[cfg(feature = "images")]
pub mod serve;
