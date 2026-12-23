//! The Redis front end's listener: accepts connections and serves each
//! with [`resp::serve`] against one [`RedisCommands`] keyspace, so a
//! Redis limiter client (or `redis-benchmark`) can be pointed at a running
//! edgefront. `edgefront rls --redis ADDR` runs it beside the decision
//! service's own listener.
//!
//! - Every connection gets `TCP_NODELAY`, as Redis sets it, since a
//!   client waits for each answer (or each pipeline's answers) before it
//!   sends more.
//! - Connection ids start at 1 and count up, as `CLIENT ID` and `HELLO`
//!   report them.
//! - Expired keys are dropped by [`RedisCommands::sweep`] every
//!   [`RedisServer::with_sweep_every`] (100 ms by default, Redis's own
//!   ten times a second), besides when a command touches them.
//! - At most [`RedisServer::with_max_connections`] connections are open at
//!   once (10,000 by default, Redis's `maxclients`); one more is answered
//!   Redis's `ERR max number of clients reached` and closed.
//! - An accept error (out of descriptors, say) is retried after 10 ms
//!   rather than ending the listener.
//! - When `shutdown` resolves, the listener stops accepting and closes
//!   every open connection, as Redis does on `SHUTDOWN`.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio::task::JoinSet;

use super::resp::{self, Credentials, Limits, Session};
use super::resp_cmds::RedisCommands;

/// What Redis answers a connection over `maxclients` before closing it.
pub const MAX_CLIENTS_ERROR: &[u8] = b"-ERR max number of clients reached\r\n";

/// The listener's settings. See the [module documentation](self).
#[derive(Debug, Clone)]
pub struct RedisServer {
    commands: Arc<RedisCommands>,
    credentials: Option<Arc<Credentials>>,
    limits: Limits,
    sweep_every: Duration,
    max_connections: usize,
}

/// What [`RedisServer::serve`] did, once it has stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ServeReport {
    /// Connections accepted and served.
    pub connections: u64,
    /// Connections refused for being over the limit.
    pub refused: u64,
    /// Commands answered on connections that closed before shutdown.
    pub commands: u64,
}

impl RedisServer {
    /// A listener answering from `commands`, with no password, the
    /// default [`Limits`], a sweep every 100 ms and at most 10,000
    /// connections.
    pub fn new(commands: Arc<RedisCommands>) -> RedisServer {
        RedisServer {
            commands,
            credentials: None,
            limits: Limits::default(),
            sweep_every: Duration::from_millis(100),
            max_connections: 10_000,
        }
    }

    /// Requires `AUTH` (or `HELLO ... AUTH`) with these credentials.
    pub fn with_credentials(mut self, credentials: Credentials) -> RedisServer {
        self.credentials = Some(Arc::new(credentials));
        self
    }

    /// Each connection's bounds.
    pub fn with_limits(mut self, limits: Limits) -> RedisServer {
        self.limits = limits;
        self
    }

    /// How often expired keys are dropped; at least a millisecond.
    pub fn with_sweep_every(mut self, every: Duration) -> RedisServer {
        self.sweep_every = every.max(Duration::from_millis(1));
        self
    }

    /// The most connections open at once; at least one.
    pub fn with_max_connections(mut self, n: usize) -> RedisServer {
        self.max_connections = n.max(1);
        self
    }

    /// The commands every connection is answered from.
    pub fn commands(&self) -> &Arc<RedisCommands> {
        &self.commands
    }

    /// Serves on `listener` until `shutdown` resolves, then closes every
    /// connection.
    pub async fn serve(
        self,
        listener: TcpListener,
        shutdown: impl Future<Output = ()>,
    ) -> ServeReport {
        let limits = Arc::new(self.limits);
        let commands_done = Arc::new(AtomicU64::new(0));
        let mut connections: JoinSet<()> = JoinSet::new();
        let mut report = ServeReport::default();
        let mut sweep = tokio::time::interval(self.sweep_every);
        sweep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut next_id: u64 = 1;
        tokio::pin!(shutdown);
        loop {
            tokio::select! {
                () = &mut shutdown => break,
                _ = sweep.tick() => {
                    self.commands.sweep();
                }
                Some(_) = connections.join_next(), if !connections.is_empty() => {}
                accepted = listener.accept() => {
                    let (mut stream, _) = match accepted {
                        Ok(a) => a,
                        Err(_) => {
                            tokio::time::sleep(Duration::from_millis(10)).await;
                            continue;
                        }
                    };
                    if connections.len() >= self.max_connections {
                        report.refused += 1;
                        connections.spawn(async move {
                            let _ = stream.write_all(MAX_CLIENTS_ERROR).await;
                            let _ = stream.shutdown().await;
                        });
                        continue;
                    }
                    let _ = stream.set_nodelay(true);
                    report.connections += 1;
                    let id = next_id;
                    next_id += 1;
                    let mut session = Session::new(id, self.credentials.clone());
                    let commands = self.commands.clone();
                    let limits = limits.clone();
                    let done = commands_done.clone();
                    connections.spawn(async move {
                        if let Ok(r) = resp::serve(stream, &mut session, &*commands, &limits).await {
                            done.fetch_add(r.commands, Ordering::Relaxed);
                        }
                    });
                }
            }
        }
        connections.shutdown().await;
        report.commands = commands_done.load(Ordering::Relaxed);
        report
    }
}

#[cfg(test)]
mod tests;
