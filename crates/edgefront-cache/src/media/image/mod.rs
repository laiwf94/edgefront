//! The image pipeline: a request for a cached image may ask for a width, a
//! height, a fit, a quality and an output format, and the cache answers with
//! that variant of the source, transformed once and then cached under its
//! own key.
//!
//! [`options`] reads and validates what a request asks for, from its query
//! parameters and client hint headers.

pub mod options;
