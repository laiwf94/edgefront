//! The web application firewall.
//!
//! Rules are written in SecLang, ModSecurity's rule language, so the OWASP
//! Core Rule Set (vendored under `crates/edgefront-shield/crs`) and rules
//! written for ModSecurity load unchanged. [`seclang`] parses them into
//! typed directives with line-accurate errors, and [`transform`] holds the
//! transformation functions rules apply to values before matching.

pub mod seclang;
pub mod transform;
