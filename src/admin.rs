//! The admin listener: health, metrics, purges, the memory tier's
//! eviction policy and the disk tier's disks.
//!
//! It binds to localhost by default. `POST /purge`, `PUT /eviction` and
//! `POST /disks/include` and `/disks/exclude` need the admin token as a
//! bearer token; without a configured token they are off. The
//! routing, token check and JSON errors come from `edgefront_core::admin`;
//! this module holds cachet's routes.

use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use edgefront_cache::store::evict::PolicyKind;
use edgefront_cache::store::multidisk::health::DiskRef;
use edgefront_core::admin::{BearerToken, Router, json, problem};
use edgefront_core::metrics;
use http::header::{self, HeaderValue};
use http::{Method, Request, Response, StatusCode};
use hyper::body::Incoming;

pub use edgefront_core::admin::{Refusal, read_body};

/// The largest `PUT /eviction` body read.
const MAX_EVICTION_BODY: usize = 1024;

/// The largest `POST /disks/include` or `/disks/exclude` body read: a
/// disk's position or its path.
const MAX_DISK_BODY: usize = 8192;

use crate::cluster::{Cluster, PEER_PATH};
use crate::proxy::Proxy;
use crate::purge::{self, MAX_PURGE_BODY};
use crate::respond::{Body, full};

/// What cachet's admin routes share.
pub struct Admin {
    proxy: Arc<Proxy>,
    token: Option<BearerToken>,
    cluster: Option<Arc<Cluster>>,
}

impl Admin {
    pub fn new(proxy: Arc<Proxy>, token: Option<&str>, cluster: Option<Arc<Cluster>>) -> Self {
        Admin {
            proxy,
            token: token.map(BearerToken::new),
            cluster,
        }
    }

    /// The admin API: `GET /healthz`, `GET /metrics`, `POST /purge`, `GET`
    /// and `PUT /eviction`, `GET /disks`, `POST /disks/include` and
    /// `/disks/exclude`, and the peer purge endpoint.
    pub fn router(self) -> Router<Admin> {
        Router::new(Arc::new(self))
            .health()
            .route(
                Method::GET,
                "/metrics",
                |admin: Arc<Admin>, _, _| async move { admin.metrics() },
            )
            .route(
                Method::POST,
                "/purge",
                |admin: Arc<Admin>, req, peer| async move { admin.purge(req, peer).await },
            )
            .route(
                Method::GET,
                "/eviction",
                |admin: Arc<Admin>, _, _| async move { admin.eviction() },
            )
            .route(
                Method::PUT,
                "/eviction",
                |admin: Arc<Admin>, req, peer| async move { admin.set_eviction(req, peer).await },
            )
            .route(
                Method::GET,
                "/disks",
                |admin: Arc<Admin>, _, _| async move { admin.disks() },
            )
            .route(
                Method::POST,
                "/disks/include",
                |admin: Arc<Admin>, req, peer| async move {
                    admin.change_disk(req, peer, DiskChange::Include).await
                },
            )
            .route(
                Method::POST,
                "/disks/exclude",
                |admin: Arc<Admin>, req, peer| async move {
                    admin.change_disk(req, peer, DiskChange::Exclude).await
                },
            )
            .any(PEER_PATH, |admin: Arc<Admin>, req, peer| async move {
                match &admin.cluster {
                    Some(cluster) => cluster.receive(req, peer).await,
                    None => problem(StatusCode::NOT_FOUND, "this node is not in a cluster"),
                }
            })
    }

    fn metrics(&self) -> Response<Body> {
        let p = &self.proxy;
        let mut body = p.metrics.render(&p.cache, &p.pool, p.in_flight());
        if let Some(tier) = p.tier() {
            body.push_str(&crate::metrics::render_tier(tier));
        }
        p.compressor().stats().render(&mut body, "cachet");
        let mut resp = Response::new(full(body));
        resp.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static(metrics::CONTENT_TYPE),
        );
        resp
    }

    fn authorized(&self, req: &Request<Incoming>) -> Result<(), Refusal> {
        let Some(expected) = &self.token else {
            return Err(Refusal {
                status: StatusCode::FORBIDDEN,
                message: "this admin API is disabled: set CACHET_ADMIN_TOKEN",
            });
        };
        expected.check(req.headers())
    }

    /// The memory tier's eviction policy.
    fn eviction(&self) -> Response<Body> {
        let policy = self.proxy.cache.memory().policy();
        json(StatusCode::OK, &serde_json::json!({ "policy": policy }))
    }

    /// Switches the memory tier to the policy named in `{"policy": ...}`
    /// while it serves, keeping every stored object.
    async fn set_eviction(&self, req: Request<Incoming>, peer: SocketAddr) -> Response<Body> {
        if let Err(refusal) = self.authorized(&req) {
            tracing::warn!(peer = %peer, status = refusal.status.as_u16(), "eviction change refused");
            return refusal.into_response();
        }
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Change {
            policy: PolicyKind,
        }
        let body = match read_body(req.into_body(), MAX_EVICTION_BODY).await {
            Ok(b) => b,
            Err(refusal) => return refusal.into_response(),
        };
        let change: Change = match serde_json::from_slice(&body) {
            Ok(c) => c,
            Err(e) => {
                return problem(
                    StatusCode::BAD_REQUEST,
                    &format!("invalid eviction request: {e}"),
                );
            }
        };
        let cache = self.proxy.cache.clone();
        // Each shard is rebuilt under its own lock; off the runtime, so a
        // large store does not hold up the listener's other connections.
        let previous = tokio::task::spawn_blocking(move || cache.set_eviction(change.policy)).await;
        let Ok(previous) = previous else {
            return problem(StatusCode::INTERNAL_SERVER_ERROR, "eviction change failed");
        };
        tracing::info!(peer = %peer, from = %previous, to = %change.policy, "eviction policy changed");
        json(
            StatusCode::OK,
            &serde_json::json!({ "policy": change.policy, "previous": previous }),
        )
    }

    /// Every disk of the disk tier: state, why it is excluded, errors and
    /// contents ([`edgefront_cache::store::multidisk::DiskSet::statuses`]).
    fn disks(&self) -> Response<Body> {
        let Some(set) = self.proxy.cache.disk() else {
            return problem(StatusCode::NOT_FOUND, "this node has no disk tier");
        };
        json(
            StatusCode::OK,
            &serde_json::json!({
                "eligible": set.eligible().count_ones(),
                "disks": set.statuses(),
                "rebalance": self.proxy.cache.rebalance_progress(),
            }),
        )
    }

    /// Takes the disk named in `{"disk": n}` or `{"path": "..."}` out of
    /// use, or puts an excluded one back after emptying it.
    async fn change_disk(
        &self,
        req: Request<Incoming>,
        peer: SocketAddr,
        change: DiskChange,
    ) -> Response<Body> {
        if let Err(refusal) = self.authorized(&req) {
            tracing::warn!(peer = %peer, status = refusal.status.as_u16(), "disk change refused");
            return refusal.into_response();
        }
        let body = match read_body(req.into_body(), MAX_DISK_BODY).await {
            Ok(b) => b,
            Err(refusal) => return refusal.into_response(),
        };
        let disk_ref = match DiskRef::parse(&body) {
            Ok(r) => r,
            Err(e) => return problem(StatusCode::BAD_REQUEST, &e),
        };
        let cache = self.proxy.cache.clone();
        if cache.disk().is_none() {
            return problem(StatusCode::NOT_FOUND, "this node has no disk tier");
        }
        // Including reopens and empties the disk's store: off the runtime.
        let outcome = tokio::task::spawn_blocking(move || {
            let set = cache.disk().expect("checked above");
            let d = set
                .find(&disk_ref)
                .map_err(|e| (StatusCode::NOT_FOUND, e))?;
            let changed = match change {
                DiskChange::Exclude => {
                    set.exclude(d, format!("excluded by an operator from {peer}"))
                }
                DiskChange::Include => set.include(d).map_err(|e| {
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        format!("disk {d} stays excluded: {e}"),
                    )
                })?,
            };
            let status = set.statuses().swap_remove(d);
            Ok::<_, (StatusCode, String)>((d, changed, status))
        })
        .await;
        match outcome {
            Ok(Ok((d, changed, status))) => {
                tracing::info!(peer = %peer, disk = d, action = change.as_str(), changed, "disk change");
                // The disk is back, empty: move its share of the objects
                // to it in the background.
                if changed && matches!(change, DiskChange::Include) {
                    self.proxy.cache.rebalance();
                }
                json(
                    StatusCode::OK,
                    &serde_json::json!({ "changed": changed, "disk": status }),
                )
            }
            Ok(Err((code, message))) => problem(code, &message),
            Err(_) => problem(StatusCode::INTERNAL_SERVER_ERROR, "disk change failed"),
        }
    }

    async fn purge(&self, req: Request<Incoming>, peer: SocketAddr) -> Response<Body> {
        if let Err(refusal) = self.authorized(&req) {
            tracing::warn!(peer = %peer, status = refusal.status.as_u16(), "purge refused");
            return refusal.into_response();
        }
        let body = match read_body(req.into_body(), MAX_PURGE_BODY).await {
            Ok(b) => b,
            Err(refusal) => return refusal.into_response(),
        };
        let targets = match purge::parse_request(&body) {
            Ok(t) => t,
            Err(e) => return problem(StatusCode::BAD_REQUEST, &e),
        };
        let (removed, id) = match &self.cluster {
            Some(cluster) => {
                let (removed, id) = cluster.purge_local(&targets).await;
                (removed, Some(id))
            }
            None => (self.proxy.cache.purge(&targets).await, None),
        };
        let m = &self.proxy.metrics;
        m.purges_local.fetch_add(1, Ordering::Relaxed);
        m.purged_objects
            .fetch_add(removed as u64, Ordering::Relaxed);
        tracing::info!(peer = %peer, id = id.as_deref().unwrap_or(""), targets = targets.len(), removed, "purge");
        let mut body = serde_json::json!({ "removed": removed, "targets": targets.len() });
        if let Some(id) = id {
            body["id"] = id.into();
        }
        json(StatusCode::OK, &body)
    }
}

/// What `POST /disks/include` and `/disks/exclude` do.
#[derive(Debug, Clone, Copy)]
enum DiskChange {
    Include,
    Exclude,
}

impl DiskChange {
    fn as_str(self) -> &'static str {
        match self {
            DiskChange::Include => "include",
            DiskChange::Exclude => "exclude",
        }
    }
}
