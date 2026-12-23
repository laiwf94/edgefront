//! `edgefront rls`: the decision service, answering Envoy's rate limit
//! service API (`envoy.service.ratelimit.v3.RateLimitService`) over gRPC,
//! and the same decisions as JSON over HTTP, from the config files of an
//! envoyproxy/ratelimit deployment.
//!
//! ```text
//! edgefront rls [--listen ADDR] [--counters N] [--max-in-flight N]
//!               [--max-queued N] [--queue-timeout DURATION]
//!               [--redis ADDR] [--redis-max-memory BYTES]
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
//! | `GRPC_SERVER_USE_TLS`, `GRPC_SERVER_TLS_CERT`, `GRPC_SERVER_TLS_KEY` | serve TLS with this PEM certificate chain and key |
//! | `GRPC_CLIENT_TLS_CACERT`, `GRPC_CLIENT_TLS_SAN` | with TLS: require client certificates from these CAs, and this DNS or URI name in them |
//!
//! The service runs on the decision service's shared listener
//! (`edgefront_limiter::service::DecisionServer`): HTTP/2 with prior
//! knowledge (as gRPC clients do) beside HTTP/1.1 on one port, or h2 and
//! HTTP/1.1 over TLS, with `GET /healthcheck` and `GET /metrics` beside
//! the gRPC service, and the HTTP JSON API (`POST /v1/decide` and
//! `/v1/decide/batch`, `edgefront_limiter::service::http_api`) deciding
//! from the same limits and counters. At most `--max-in-flight` decisions run at once
//! (default 1,024), `--max-queued` more wait (default 4,096) for at most
//! `--queue-timeout` (default `100ms`, a Go duration), and the rest are
//! refused with `UNAVAILABLE`. Counters live in this process, for at most
//! `--counters` descriptor keys (default 1,048,576), each holding its
//! current window. The files are read once, at start.
//!
//! With `--redis ADDR` the Redis front end listens there too
//! (`edgefront_limiter::service::resp_server`): RESP2 and RESP3 with
//! redis-cell's `CL.THROTTLE` and the `INCR` and `EXPIRE` window commands,
//! so a Redis limiter client points at edgefront instead of a Redis. Its
//! keys are its own, held in this process, at most `--redis-max-memory`
//! bytes of them (default 256 MiB, Redis's `maxmemory` with `noeviction`).
//! `REDIS_PASSWORD`, when set and not empty, is the password its clients
//! must give with `AUTH`.
//!
//! Exit codes follow the rest of the binary: 0 after SIGTERM or SIGINT, 2
//! for bad usage, settings or config, 1 when it cannot listen. The log is
//! JSON on stdout, filtered by `EDGEFRONT_LOG` (default `info`); its first
//! line, `listening`, names the bound address in `rls`, and the Redis
//! front end's in `redis` when it listens.

use std::net::SocketAddr;
use std::process::ExitCode;
use std::sync::Arc;

use std::time::Duration;

use edgefront_core::config::go::parse_duration;
use edgefront_limiter::descriptor::DescriptorLimiter;
use edgefront_limiter::service::http_api::HttpApi;
use edgefront_limiter::service::resp::Credentials;
use edgefront_limiter::service::resp_cmds::{KeyspaceOptions, RedisCommands};
use edgefront_limiter::service::resp_server::RedisServer;
use edgefront_limiter::service::rls::{RateLimitService, ResponseHeaders};
use edgefront_limiter::service::rls_config::{self, RlsSettings};
use edgefront_limiter::service::{
    DecisionServer, ServiceOptions, TlsFiles, server_limits, tls_acceptor,
};
use tracing_subscriber::EnvFilter;

const USAGE: &str = "usage: edgefront rls [--listen ADDR] [--counters N] [--max-in-flight N] \
                     [--max-queued N] [--queue-timeout DURATION] [--redis ADDR] \
                     [--redis-max-memory BYTES]\n";

/// The counters the service keeps when `--counters` is not given.
pub const DEFAULT_COUNTERS: usize = 1 << 20;

/// What the command line and the environment ask for.
#[derive(Debug, PartialEq)]
struct Options {
    listen: SocketAddr,
    counters: usize,
    settings: RlsSettings,
    headers: Option<ResponseHeaders>,
    service: ServiceOptions,
    tls: Option<TlsFiles>,
    redis: Option<RedisOptions>,
}

/// The Redis front end's listener, when `--redis` asks for one.
#[derive(Debug, PartialEq)]
struct RedisOptions {
    listen: SocketAddr,
    max_memory: usize,
    password: Option<String>,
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
    let mut service = ServiceOptions::default();
    let mut redis = None;
    let mut redis_max_memory = None;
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
            "--max-in-flight" => {
                service.admission.max_in_flight = value
                    .parse()
                    .ok()
                    .filter(|&n: &usize| n > 0)
                    .ok_or_else(|| format!("--max-in-flight {value:?} is not a positive count"))?;
            }
            "--max-queued" => {
                service.admission.max_queued = value
                    .parse()
                    .map_err(|_| format!("--max-queued {value:?} is not a count"))?;
            }
            "--queue-timeout" => {
                service.admission.queue_timeout = parse_duration(value)
                    .and_then(|n| u64::try_from(n).ok())
                    .map(Duration::from_nanos)
                    .ok_or_else(|| {
                        format!("--queue-timeout {value:?} is not a duration such as 100ms")
                    })?;
            }
            "--redis" => {
                redis = Some(
                    value
                        .parse()
                        .map_err(|_| format!("--redis {value:?} is not an address and port"))?,
                );
            }
            "--redis-max-memory" => {
                redis_max_memory = Some(value.parse().ok().filter(|&n: &usize| n > 0).ok_or_else(
                    || format!("--redis-max-memory {value:?} is not a positive byte count"),
                )?);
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
    let tls = match var("GRPC_SERVER_USE_TLS") {
        Some(v) => go_bool("GRPC_SERVER_USE_TLS", &v)?,
        None => false,
    };
    let tls = if tls {
        let file = |name: &str| {
            var(name)
                .filter(|v| !v.is_empty())
                .ok_or_else(|| format!("GRPC_SERVER_USE_TLS is set but {name} is not"))
        };
        service.client_san = var("GRPC_CLIENT_TLS_SAN").filter(|v| !v.is_empty());
        let client_ca_file = var("GRPC_CLIENT_TLS_CACERT").filter(|v| !v.is_empty());
        if service.client_san.is_some() && client_ca_file.is_none() {
            return Err("GRPC_CLIENT_TLS_SAN needs GRPC_CLIENT_TLS_CACERT".to_owned());
        }
        Some(TlsFiles {
            cert_file: file("GRPC_SERVER_TLS_CERT")?,
            key_file: file("GRPC_SERVER_TLS_KEY")?,
            client_ca_file,
        })
    } else {
        None
    };
    let redis = match (redis, redis_max_memory) {
        (Some(listen), max_memory) => Some(RedisOptions {
            listen,
            max_memory: max_memory.unwrap_or_else(|| KeyspaceOptions::default().max_memory),
            password: var("REDIS_PASSWORD").filter(|p| !p.is_empty()),
        }),
        (None, Some(_)) => return Err("--redis-max-memory needs --redis".to_owned()),
        (None, None) => None,
    };
    Ok(Options {
        listen,
        counters,
        settings,
        headers,
        service,
        tls,
        redis,
    })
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
    let acceptor = match options.tls.as_ref().map(tls_acceptor).transpose() {
        Ok(a) => a,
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

    let runtime = match runtime() {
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
        let bound = socket.local_addr().unwrap_or(options.listen);
        let redis = match &options.redis {
            Some(r) => match tokio::net::TcpListener::bind(r.listen).await {
                Ok(s) => {
                    let addr = s.local_addr().unwrap_or(r.listen);
                    Some((s, addr, r))
                }
                Err(e) => {
                    tracing::error!(listen = %r.listen, error = %e, "cannot listen");
                    return ExitCode::FAILURE;
                }
            },
            None => None,
        };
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
        match &redis {
            Some((_, addr, _)) => {
                tracing::info!(rls = %bound, redis = %addr, tls = acceptor.is_some(), "listening");
            }
            None => tracing::info!(rls = %bound, tls = acceptor.is_some(), "listening"),
        }
        tracing::info!(files = loaded.files.len(), stats = %loaded.stats, "rls config loaded");
        let api = HttpApi::new(service.clone());
        let server = Arc::new(
            DecisionServer::new(options.service)
                .with_frontend(service)
                .with_frontend(api),
        );
        // One signal stops both listeners.
        let (stop, stopped) = tokio::sync::watch::channel(false);
        tokio::spawn(async move {
            crate::cli::wait_for_signal().await;
            let _ = stop.send(true);
        });
        let until_stopped = |mut rx: tokio::sync::watch::Receiver<bool>| async move {
            let _ = rx.wait_for(|s| *s).await;
        };
        let redis = redis.map(|(socket, _, r)| {
            let commands = Arc::new(RedisCommands::new(&KeyspaceOptions {
                max_memory: r.max_memory,
                ..KeyspaceOptions::default()
            }));
            let mut server = RedisServer::new(commands);
            if let Some(p) = &r.password {
                server = server.with_credentials(Credentials::password(p.clone()));
            }
            tokio::spawn(server.serve(socket, until_stopped(stopped.clone())))
        });
        let report = server
            .serve(socket, acceptor, server_limits(), until_stopped(stopped))
            .await;
        if let Some(task) = redis
            && let Ok(redis) = task.await
        {
            tracing::info!(?redis, "redis front end stopped");
        }
        tracing::info!(?report, "stopped");
        ExitCode::SUCCESS
    })
}

/// The service's runtime: tokio's multi-threaded scheduler, a worker per
/// CPU, without the LIFO slot.
///
/// With the slot, a task woken on a worker runs next on that worker and
/// cannot be stolen. A decision's stream task waking its HTTP/2
/// connection's task when it answers is such a wake, and so is the
/// connection spawning the next call's stream task, so one worker carries
/// a connection's calls one after another while the other parks, and
/// whatever that worker holds waits out its whole time slice when the host
/// preempts it. Without the slot, both go to the worker's queue, where an
/// idle worker steals them. At 64 streams over 4 connections on the bench
/// runner's two CPUs this took the service from 148,000 to 150,000
/// decisions a second at a p99 of 0.77 to 0.80 ms to 207,000 to 214,000
/// at 0.52 to 0.54 ms, and with a process taking 20 ms of one of the two
/// CPUs every 200 ms, the p99.9 on a 4-core container from 3.05 to
/// 1.56 ms (docs/DESIGN.md, "The runtime's LIFO slot").
///
/// Turning the slot off needs tokio's `tokio_unstable` cfg, which
/// .cargo/config.toml sets for every build; a build whose RUSTFLAGS
/// replace it keeps the slot.
fn runtime() -> std::io::Result<tokio::runtime::Runtime> {
    runtime_builder().build()
}

/// [`runtime`]'s settings.
fn runtime_builder() -> tokio::runtime::Builder {
    let mut builder = tokio::runtime::Builder::new_multi_thread();
    builder.enable_all();
    #[cfg(tokio_unstable)]
    builder.disable_lifo_slot();
    builder
}

#[cfg(test)]
mod tests {
    use super::*;
    use edgefront_limiter::service::Admission;
    use std::collections::HashMap;

    fn parse(args: &[&str], env: &[(&str, &str)]) -> Result<Options, String> {
        let env: HashMap<String, String> = env
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let args: Vec<String> = args.iter().map(|a| (*a).to_owned()).collect();
        options(&args, |k| env.get(k).cloned())
    }

    /// When a task spawned by a busy worker starts, measured from the
    /// spawn, on a runtime of two workers built by `builder`.
    fn spawned_while_busy(mut builder: tokio::runtime::Builder) -> Duration {
        const BUSY: Duration = Duration::from_millis(300);
        let rt = builder.worker_threads(2).build().unwrap();
        rt.block_on(async {
            // Both workers up and parked first.
            for _ in 0..4 {
                tokio::spawn(async {}).await.unwrap();
            }
            tokio::spawn(async {
                let spawned = std::time::Instant::now();
                let (tx, rx) = tokio::sync::oneshot::channel();
                tokio::spawn(async move {
                    let _ = tx.send(spawned.elapsed());
                });
                // The spawning worker stays busy, as one preempted by the
                // host does.
                std::thread::sleep(BUSY);
                rx.await.unwrap()
            })
            .await
            .unwrap()
        })
    }

    #[test]
    fn the_runtime_lets_an_idle_worker_take_a_busy_workers_task() {
        let started = spawned_while_busy(runtime_builder());
        assert!(
            started < Duration::from_millis(150),
            "the task waited {started:?} for the worker that spawned it"
        );
        // The default keeps it in that worker's LIFO slot, where the other
        // worker cannot steal it.
        let mut lifo = tokio::runtime::Builder::new_multi_thread();
        lifo.enable_all();
        let started = spawned_while_busy(lifo);
        assert!(
            started >= Duration::from_millis(300),
            "with the slot the task started after {started:?}"
        );
    }

    #[test]
    #[allow(clippy::assertions_on_constants)] // the build's flags are the point
    fn the_build_has_tokio_unstable() {
        // .cargo/config.toml sets it; without it the service keeps the
        // LIFO slot.
        assert!(cfg!(tokio_unstable));
    }

    #[test]
    fn defaults_are_the_services() {
        let o = parse(&[], &[]).unwrap();
        assert_eq!(o.listen, "0.0.0.0:8081".parse().unwrap());
        assert_eq!(o.counters, DEFAULT_COUNTERS);
        assert_eq!(o.settings, RlsSettings::default());
        assert_eq!(o.headers, None);
        assert_eq!(o.service, ServiceOptions::default());
        assert_eq!(o.tls, None);
        assert_eq!(o.redis, None);
    }

    #[test]
    fn the_redis_front_end_comes_from_the_flags() {
        let o = parse(&["--redis", "127.0.0.1:6379"], &[]).unwrap();
        assert_eq!(
            o.redis,
            Some(RedisOptions {
                listen: "127.0.0.1:6379".parse().unwrap(),
                max_memory: KeyspaceOptions::default().max_memory,
                password: None,
            })
        );
        let o = parse(
            &["--redis-max-memory", "1048576", "--redis", "[::1]:7000"],
            &[("REDIS_PASSWORD", "pw")],
        )
        .unwrap();
        assert_eq!(
            o.redis,
            Some(RedisOptions {
                listen: "[::1]:7000".parse().unwrap(),
                max_memory: 1 << 20,
                password: Some("pw".to_owned()),
            })
        );
        let o = parse(&["--redis", "0.0.0.0:6379"], &[("REDIS_PASSWORD", "")]).unwrap();
        assert_eq!(o.redis.unwrap().password, None);
        // The password alone does not start a listener.
        assert_eq!(parse(&[], &[("REDIS_PASSWORD", "pw")]).unwrap().redis, None);
        assert!(parse(&["--redis", "6379"], &[]).is_err());
        assert!(
            parse(
                &["--redis", "127.0.0.1:6379", "--redis-max-memory", "0"],
                &[]
            )
            .is_err()
        );
        assert!(
            parse(
                &["--redis", "127.0.0.1:6379", "--redis-max-memory", "1k"],
                &[]
            )
            .is_err()
        );
        assert!(parse(&["--redis-max-memory", "1024"], &[]).is_err());
    }

    #[test]
    fn admission_comes_from_the_flags() {
        let o = parse(
            &[
                "--max-in-flight",
                "8",
                "--max-queued",
                "0",
                "--queue-timeout",
                "1.5s",
            ],
            &[],
        )
        .unwrap();
        assert_eq!(
            o.service.admission,
            Admission {
                max_in_flight: 8,
                max_queued: 0,
                queue_timeout: Duration::from_millis(1500),
            }
        );
        assert!(parse(&["--max-in-flight", "0"], &[]).is_err());
        assert!(parse(&["--max-queued", "-1"], &[]).is_err());
        assert!(parse(&["--queue-timeout", "100"], &[]).is_err());
        assert!(parse(&["--queue-timeout", "-1s"], &[]).is_err());
    }

    #[test]
    fn tls_comes_from_the_services_variables() {
        // Without GRPC_SERVER_USE_TLS the files are not read.
        let o = parse(&[], &[("GRPC_SERVER_TLS_CERT", "/c.pem")]).unwrap();
        assert_eq!(o.tls, None);
        let env = [
            ("GRPC_SERVER_USE_TLS", "true"),
            ("GRPC_SERVER_TLS_CERT", "/tls/cert.pem"),
            ("GRPC_SERVER_TLS_KEY", "/tls/key.pem"),
        ];
        let o = parse(&[], &env).unwrap();
        assert_eq!(
            o.tls,
            Some(TlsFiles {
                cert_file: "/tls/cert.pem".into(),
                key_file: "/tls/key.pem".into(),
                client_ca_file: None,
            })
        );
        assert_eq!(o.service.client_san, None);
        let mut mtls = env.to_vec();
        mtls.push(("GRPC_CLIENT_TLS_CACERT", "/tls/ca.pem"));
        mtls.push(("GRPC_CLIENT_TLS_SAN", "envoy.internal"));
        let o = parse(&[], &mtls).unwrap();
        assert_eq!(
            o.tls.unwrap().client_ca_file.as_deref(),
            Some("/tls/ca.pem")
        );
        assert_eq!(o.service.client_san.as_deref(), Some("envoy.internal"));

        let e = parse(&[], &env[..2]).unwrap_err();
        assert!(e.contains("GRPC_SERVER_TLS_KEY"), "{e}");
        let e = parse(&[], &[env[0], env[2]]).unwrap_err();
        assert!(e.contains("GRPC_SERVER_TLS_CERT"), "{e}");
        let mut san_only = env.to_vec();
        san_only.push(("GRPC_CLIENT_TLS_SAN", "envoy.internal"));
        assert!(parse(&[], &san_only).is_err());
        assert!(parse(&[], &[("GRPC_SERVER_USE_TLS", "on")]).is_err());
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
