//! `edgefront rls`: the decision service, answering Envoy's rate limit
//! service API (`envoy.service.ratelimit.v3.RateLimitService`) over gRPC
//! from the config files of an envoyproxy/ratelimit deployment.
//!
//! ```text
//! edgefront rls [--listen ADDR] [--counters N]
//! ```
//!
//! The settings are the service's own environment variables, so a
//! deployment moves over by changing its image:
//!
//! | variable | meaning |
//! |---|---|
//! | `GRPC_HOST`, `GRPC_PORT` | the gRPC listener, default `0.0.0.0` and `8081`; `--listen` overrides both |
//! | `RUNTIME_ROOT`, `RUNTIME_SUBDIRECTORY`, `RUNTIME_APPDIRECTORY`, `RUNTIME_IGNOREDOTFILES`, `MERGE_DOMAIN_CONFIG` | where the YAML files are and how they combine ([`rls_config`]) |
//! | `SHADOW_MODE`, `QUOTA_MODE`, `RESPONSE_DYNAMIC_METADATA` | the whole-response settings |
//! | `LIMIT_RESPONSE_HEADERS_ENABLED` | add `RateLimit-*` headers to the answers, named by `LIMIT_LIMIT_HEADER`, `LIMIT_REMAINING_HEADER` and `LIMIT_RESET_HEADER` |
//!
//! The listener speaks HTTP/2 with prior knowledge (as gRPC clients do)
//! beside HTTP/1.1 on one port. Counters live in this process, at most
//! `--counters` windows (default 1,048,576). The files are read once, at
//! start.
//!
//! Exit codes follow the rest of the binary: 0 after SIGTERM or SIGINT, 2
//! for bad usage, settings or config, 1 when it cannot listen. The log is
//! JSON on stdout, filtered by `EDGEFRONT_LOG` (default `info`); its first
//! line, `listening`, names the bound address in `rls`.

use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use edgefront_core::config::Http2;
use edgefront_core::h2::Settings;
use edgefront_core::listener::{Handler, ServerLimits, serve};
use edgefront_limiter::descriptor::DescriptorLimiter;
use edgefront_limiter::service::rls::{RateLimitService, ResponseHeaders};
use edgefront_limiter::service::rls_config::{self, RlsSettings};
use hyper::body::Incoming;
use tracing_subscriber::EnvFilter;

const USAGE: &str = "usage: edgefront rls [--listen ADDR] [--counters N]\n";

/// The counters the service keeps when `--counters` is not given.
pub const DEFAULT_COUNTERS: usize = 1 << 20;

/// What the command line and the environment ask for.
#[derive(Debug, PartialEq)]
struct Options {
    listen: SocketAddr,
    counters: usize,
    settings: RlsSettings,
    headers: Option<ResponseHeaders>,
}

/// A boolean as the service reads one (Go's `strconv.ParseBool`).
fn go_bool(name: &str, text: &str) -> Result<bool, String> {
    match text {
        "1" | "t" | "T" | "TRUE" | "true" | "True" => Ok(true),
        "0" | "f" | "F" | "FALSE" | "false" | "False" => Ok(false),
        _ => Err(format!("{name}: invalid boolean '{text}'")),
    }
}

fn options(args: &[String], var: impl Fn(&str) -> Option<String>) -> Result<Options, String> {
    let host = var("GRPC_HOST").unwrap_or_else(|| "0.0.0.0".to_owned());
    let port = var("GRPC_PORT").unwrap_or_else(|| "8081".to_owned());
    let mut listen = None;
    let mut counters = DEFAULT_COUNTERS;
    let mut rest = args.iter();
    while let Some(flag) = rest.next() {
        let value = rest.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--listen" => {
                listen = Some(
                    value
                        .parse()
                        .map_err(|_| format!("--listen {value:?} is not an address and port"))?,
                );
            }
            "--counters" => {
                counters = value
                    .parse()
                    .ok()
                    .filter(|&n: &usize| n > 0)
                    .ok_or_else(|| format!("--counters {value:?} is not a positive count"))?;
            }
            _ => return Err(format!("unknown flag {flag:?}")),
        }
    }
    let listen = match listen {
        Some(l) => l,
        None => {
            let port: u16 = port
                .parse()
                .map_err(|_| format!("GRPC_PORT: {port:?} is not a port"))?;
            let ip = host
                .parse()
                .map_err(|_| format!("GRPC_HOST: {host:?} is not an IP address"))?;
            SocketAddr::new(ip, port)
        }
    };
    let settings = RlsSettings::from_env(&var)?;
    let enabled = match var("LIMIT_RESPONSE_HEADERS_ENABLED") {
        Some(v) => go_bool("LIMIT_RESPONSE_HEADERS_ENABLED", &v)?,
        None => false,
    };
    let headers = enabled.then(|| {
        let mut h = ResponseHeaders::default();
        if let Some(v) = var("LIMIT_LIMIT_HEADER") {
            h.limit = v;
        }
        if let Some(v) = var("LIMIT_REMAINING_HEADER") {
            h.remaining = v;
        }
        if let Some(v) = var("LIMIT_RESET_HEADER") {
            h.reset = v;
        }
        h
    });
    Ok(Options {
        listen,
        counters,
        settings,
        headers,
    })
}

/// The service as the listener's handler.
struct Rls(RateLimitService);

impl Handler for Rls {
    type Body = tonic::body::Body;

    async fn call(
        self: Arc<Self>,
        req: http::Request<Incoming>,
        _: SocketAddr,
    ) -> http::Response<tonic::body::Body> {
        self.0.call(req.map(tonic::body::Body::new)).await
    }
}

/// Runs `edgefront rls` with the arguments after `rls`.
pub fn run(args: &[String]) -> ExitCode {
    if matches!(args, [h] if h == "-h" || h == "--help") {
        print!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let options = match options(args, |k| std::env::var(k).ok()) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("edgefront: {e}");
            eprint!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let loaded = match rls_config::load_settings(&options.settings) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("edgefront: {e}");
            return ExitCode::from(2);
        }
    };

    let filter =
        EnvFilter::try_from_env("EDGEFRONT_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .with_current_span(false)
        .init();

    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("edgefront: cannot start the runtime: {e}");
            return ExitCode::FAILURE;
        }
    };
    runtime.block_on(async {
        let socket = match tokio::net::TcpListener::bind(options.listen).await {
            Ok(s) => s,
            Err(e) => {
                tracing::error!(listen = %options.listen, error = %e, "cannot listen");
                return ExitCode::FAILURE;
            }
        };
        let bound = socket.local_addr().map_or(options.listen, |a| a);
        let mut service =
            options
                .settings
                .service(RateLimitService::new(Arc::new(DescriptorLimiter::new(
                    loaded.config,
                    options.counters,
                ))));
        if let Some(h) = options.headers {
            service = service.with_response_headers(h);
        }
        tracing::info!(rls = %bound, "listening");
        tracing::info!(files = loaded.files.len(), stats = %loaded.stats, "rls config loaded");
        let limits = ServerLimits {
            http2: Some(Settings::from(&Http2 {
                cleartext: true,
                ..Http2::default()
            })),
            ..ServerLimits::default()
        };
        let report = serve(
            socket,
            Arc::new(Rls(service)),
            limits,
            crate::cli::wait_for_signal(),
        )
        .await;
        tracing::info!(?report, "stopped");
        ExitCode::SUCCESS
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn parse(args: &[&str], env: &[(&str, &str)]) -> Result<Options, String> {
        let env: HashMap<String, String> = env
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        options(&args, |k| env.get(k).cloned())
    }

    #[test]
    fn defaults_are_the_services() {
        let o = parse(&[], &[]).unwrap();
        assert_eq!(o.listen, "0.0.0.0:8081".parse().unwrap());
        assert_eq!(o.counters, DEFAULT_COUNTERS);
        assert_eq!(o.settings, RlsSettings::default());
        assert_eq!(o.headers, None);
    }

    #[test]
    fn the_listener_comes_from_grpc_host_and_port_or_the_flag() {
        let o = parse(&[], &[("GRPC_HOST", "127.0.0.1"), ("GRPC_PORT", "9091")]).unwrap();
        assert_eq!(o.listen, "127.0.0.1:9091".parse().unwrap());
        let o = parse(&["--listen", "[::1]:7000"], &[("GRPC_PORT", "9091")]).unwrap();
        assert_eq!(o.listen, "[::1]:7000".parse().unwrap());
        assert!(parse(&[], &[("GRPC_PORT", "http")]).is_err());
        assert!(parse(&[], &[("GRPC_HOST", "localhost")]).is_err());
        assert!(parse(&["--listen", "nowhere"], &[]).is_err());
    }

    #[test]
    fn counters_must_be_a_positive_count() {
        assert_eq!(parse(&["--counters", "64"], &[]).unwrap().counters, 64);
        assert!(parse(&["--counters", "0"], &[]).is_err());
        assert!(parse(&["--counters", "-1"], &[]).is_err());
        assert!(parse(&["--counters"], &[]).is_err());
        assert!(parse(&["--port", "1"], &[]).is_err());
    }

    #[test]
    fn settings_and_headers_come_from_the_services_variables() {
        let o = parse(
            &[],
            &[
                ("RUNTIME_ROOT", "/data"),
                ("RUNTIME_APPDIRECTORY", "ratelimit"),
                ("SHADOW_MODE", "T"),
                ("LIMIT_RESPONSE_HEADERS_ENABLED", "true"),
                ("LIMIT_RESET_HEADER", "X-Reset"),
            ],
        )
        .unwrap();
        assert_eq!(o.settings.runtime_root, std::path::PathBuf::from("/data"));
        assert_eq!(o.settings.runtime_app_directory, "ratelimit");
        assert!(o.settings.shadow_mode);
        let h = o.headers.unwrap();
        assert_eq!(h.limit, "RateLimit-Limit");
        assert_eq!(h.reset, "X-Reset");
        assert!(parse(&[], &[("LIMIT_RESPONSE_HEADERS_ENABLED", "yes")]).is_err());
        assert!(parse(&[], &[("QUOTA_MODE", "on")]).is_err());
    }
}
