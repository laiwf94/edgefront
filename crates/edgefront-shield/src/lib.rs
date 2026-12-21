//! Abuse controls for edgefront.
//!
//! [`waf`] is the web application firewall: a parser for the subset of
//! ModSecurity's SecLang that the OWASP Core Rule Set is written in, and
//! the engine that runs those rules on requests and responses.

#![forbid(unsafe_code)]

pub mod waf;
