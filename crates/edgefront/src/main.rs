//! The edgefront binary. It wires the core runtime and the cache into a node
//! exactly as cachet's binary did: the same flags, exit codes, `CACHET_*`
//! environment variables and JSON log fields, under its own name. The golden
//! transcripts in tests/golden hold both binaries to that.
//!
//! `edgefront proxy` runs the HTTP/1.1 proxy ported from steer instead; see
//! the `proxy` module, and `edgefront check` lints a limiter config; see
//! the `check` module. `edgefront limits` runs pacerd's TCP proxy with its
//! limits (the `limits` module), and `edgefront ctl limits` talks to its
//! admin socket (the `ctl` module). `edgefront rls` serves Envoy's rate
//! limit service API from an envoyproxy/ratelimit config (the `rls`
//! module).

mod check;
mod cli;
mod ctl;
mod limits;
mod proxy;
mod rls;

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    cli::run(&args)
}
