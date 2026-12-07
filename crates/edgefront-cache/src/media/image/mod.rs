//! The image pipeline: a request for a cached image may ask for a width, a
//! height, a fit, a quality and an output format, and the cache answers with
//! that variant of the source, transformed once and then cached under its
//! own key.
//!
//! [`options`] reads and validates what a request asks for, from its query
//! parameters and client hint headers. [`pipeline`] decodes and resizes
//! the source on a bounded worker pool, within a CPU and pixel budget, and
//! [`encode`] writes the result as AVIF, WebP or JPEG, the one the client's
//! `Accept` prefers unless the request names one.

#[cfg(feature = "images")]
pub mod encode;
pub mod options;
#[cfg(feature = "images")]
pub mod pipeline;
