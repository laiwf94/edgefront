//! Media transformed at the edge from a cached source object.
//!
//! [`image`] resizes images and converts them to the format a client
//! accepts, so one cached original serves every size and format a page asks
//! for.

pub mod image;
