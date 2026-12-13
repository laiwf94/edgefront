//! The layer's path for a request that asks for an image variant: one
//! whose server took its image parameters out with
//! [`Images::split`](crate::media::image::serve::Images::split).
//!
//! 1. **Stored variant.** The variant's key ([`VariantKey`]) is looked up.
//!    A fresh copy, or a stale one the client's `max-stale` accepts, is
//!    the answer, with the client's conditionals and range applied to it,
//!    and no decode.
//! 2. **One transform at a time.** Otherwise the request leads the
//!    variant's transform, or waits for the one under way and answers
//!    from what it stored (`collapsed`). A follower whose leader stored
//!    nothing goes on alone.
//! 3. **The source.** The leader runs the ordinary request phase for the
//!    source URL, without the client's conditionals and range and asking
//!    for the identity coding, with the fill reading the body whole, so
//!    the source is in the store before the response comes back. A source
//!    the cache holds is not fetched; the source is shared, collapsed and
//!    revalidated as any other response.
//! 4. **The transform.** A `200` source is transformed on the image pool,
//!    from the stored object when there is one, or else from the response
//!    body up to [`Images::max_source_bytes`]. The variant is stored with
//!    the source's caching headers and freshness, its surrogate keys and
//!    the variant tag, under the purge epoch taken before the source was
//!    looked up, so a purge of the source that lands meanwhile wins. A
//!    source the cache may not keep gives a variant that is served but not
//!    kept either.
//! 5. **The original.** Anything else is served as the source came: a
//!    status other than `200`, an encoded body, a source over the byte
//!    limit, and every transform the pipeline refuses (over its CPU or
//!    pixel budget, a busy pool, not an image). The refusal is counted in
//!    the image metrics and named in `Cache-Status` (`detail=image-refused-`
//!    and the reason).
//!
//! Every response on this path carries the `Vary` the options read
//! (`Accept` for `format=auto`, the client hints for `auto` sizes). A
//! `HEAD` is answered from a stored variant, and otherwise as the source,
//! untransformed: transforming only to drop the body would cost a decode.

use std::sync::Arc;

use bytes::Bytes;
use edgefront_core::body::{Body, full, text};
use edgefront_core::filter::{BoxFuture, Decision, Delivery, Exchange, RequestHead, Upstream};
use http::header::{self, HeaderMap, HeaderName, HeaderValue};
use http::{Method, Response, StatusCode};
use http_body_util::BodyExt;

use super::{CACHE_STATUS, CLIENT_CONDITIONALS, Outcome, Prefixed, Read, Shared, read_limited};
use crate::cache_control::CacheControl;
use crate::collapse::{Flight, Lead};
use crate::config::RoutePolicy;
use crate::encoding::Coding;
use crate::media::image::key::VariantKey;
use crate::media::image::options::ImageOptions;
use crate::media::image::serve::{ImageRequest, Images};
use crate::object::{CachedObject, Key, VARIANT, primary_key};
use crate::policy::{self, Freshness, Use};
use crate::respond;
use crate::slice::Layout;

/// What a variant's transform leaves its followers: the stored variant,
/// or `None` when it stored none.
pub(super) type Stored = Option<Arc<CachedObject>>;

/// The request phase for an image variant.
pub(super) async fn request(
    shared: &Arc<Shared>,
    images: &Arc<Images>,
    image: ImageRequest,
    policy: &RoutePolicy,
    req: RequestHead<'_>,
) -> Decision {
    let method = req.method.clone();
    let req_cc = CacheControl::from_headers(req.headers);
    if (method != Method::GET && method != Method::HEAD) || req_cc.no_store {
        return shared.source_request(req, false).await;
    }
    let Some(source) = primary_key(req.uri, req.headers) else {
        return Decision::Forward(None);
    };
    let client = req.headers.clone();
    let options = image.options;
    let variant = VariantKey::resolve(&source, &options, &client, images.pipeline().encoder());
    let vary = options.vary();
    if let Some(resp) = stored_variant(shared, &variant, &method, &client, &req_cc, &vary).await {
        return Decision::Respond(resp);
    }
    if method == Method::HEAD {
        return shared.source_request(req, false).await;
    }
    let lead = loop {
        match shared.image_flights.lead_or_follow(variant.key().clone()) {
            Flight::Lead(lead) => {
                // Stored by a transform that ended since the lookup.
                if let Some(resp) =
                    stored_variant(shared, &variant, &method, &client, &req_cc, &vary).await
                {
                    return Decision::Respond(resp);
                }
                break Some(lead);
            }
            Flight::Follow(follow) => match follow.wait().await {
                Ok(Some(obj)) => {
                    let mut resp = respond::from_cache(&obj, &method, &client, shared.clock.now());
                    let now = shared.clock.now();
                    let status =
                        format!("fwd=miss; collapsed; ttl={}", obj.freshness.ttl_secs(now));
                    shared.mark(&mut resp, &status, Outcome::Miss);
                    add_vary(&mut resp, &vary);
                    return Decision::Respond(resp);
                }
                Ok(None) => break None,
                // The leader went away: lead this time, or follow another.
                Err(_) => continue,
            },
        }
    };
    let epoch = shared.cache.epoch();
    for name in &CLIENT_CONDITIONALS {
        req.headers.remove(name);
    }
    req.headers.insert(
        header::ACCEPT_ENCODING,
        HeaderValue::from_static("identity"),
    );
    let job = Job {
        shared: shared.clone(),
        images: images.clone(),
        source_headers: req.headers.clone(),
        source,
        variant,
        options,
        client,
        heuristic_max: policy.heuristic_max,
        epoch,
        lead,
    };
    match shared.source_request(req, true).await {
        Decision::Respond(resp) => {
            let (mut resp, note) = job.finish(resp).await;
            note.apply(shared, &mut resp, &vary);
            Decision::Respond(resp)
        }
        Decision::Refresh(resp, refresh) => {
            let (mut resp, note) = job.finish(resp).await;
            note.apply(shared, &mut resp, &vary);
            Decision::Refresh(resp, refresh)
        }
        Decision::Forward(Some(inner)) => Decision::Forward(Some(Box::new(ImageExchange {
            inner,
            job: Some(job),
            note: Note::Original(None),
            vary,
            shared: shared.clone(),
        }))),
        Decision::Forward(None) => Decision::Forward(None),
    }
}

/// The stored variant as the answer, when it is usable for this request.
async fn stored_variant(
    shared: &Shared,
    variant: &VariantKey,
    method: &Method,
    client: &HeaderMap,
    req_cc: &CacheControl,
    vary: &[HeaderName],
) -> Option<Response<Body>> {
    let obj = shared.cache.lookup(variant.key(), client).await?;
    let now = shared.clock.now();
    let detail = match policy::decide(&obj.freshness, &obj.cc, req_cc, now) {
        Use::Fresh => "",
        Use::StaleAccepted => "; detail=max-stale",
        // A stale variant is made again from its source, which is what
        // gets revalidated.
        Use::StaleWhileRevalidate | Use::Revalidate => return None,
    };
    let outcome = if detail.is_empty() {
        Outcome::Hit
    } else {
        Outcome::Stale
    };
    let mut resp = shared.hit(&obj, method, client, detail, outcome);
    add_vary(&mut resp, vary);
    Some(resp)
}

/// Appends the options' `Vary` to a response.
fn add_vary(resp: &mut Response<Body>, vary: &[HeaderName]) {
    for name in vary {
        resp.headers_mut()
            .append(header::VARY, HeaderValue::from_name(name.clone()));
    }
}

/// The `Cache-Status` parameters of a response, after the cache's name.
fn status_params(resp: &Response<Body>, name: &str) -> String {
    resp.headers()
        .get(CACHE_STATUS)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix(name))
        .map(|v| v.trim_start_matches("; ").to_owned())
        .unwrap_or_default()
}

/// How the layer marks a response its transform job finished with.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Note {
    /// A variant: this `Cache-Status` and outcome replace the source's.
    Variant(String, Outcome),
    /// The source as it came, with its own `Cache-Status`, whose detail
    /// becomes this one when there is one.
    Original(Option<String>),
}

impl Note {
    fn apply(&self, shared: &Shared, resp: &mut Response<Body>, vary: &[HeaderName]) {
        match self {
            Note::Variant(status, outcome) => shared.mark(resp, status, *outcome),
            Note::Original(Some(detail)) => {
                let params: Vec<String> = status_params(resp, &shared.name)
                    .split("; ")
                    .filter(|p| !p.is_empty() && !p.starts_with("detail="))
                    .map(str::to_owned)
                    .collect();
                let mut status = params.join("; ");
                if !status.is_empty() {
                    status.push_str("; ");
                }
                status.push_str("detail=");
                status.push_str(detail);
                let outcome = resp
                    .extensions()
                    .get::<Outcome>()
                    .copied()
                    .unwrap_or(Outcome::Miss);
                shared.mark(resp, &status, outcome);
            }
            Note::Original(None) => {}
        }
        add_vary(resp, vary);
    }
}

/// A variant's transform, once its source is in hand.
struct Job {
    shared: Arc<Shared>,
    images: Arc<Images>,
    source: Key,
    /// The headers the source was looked up and fetched with.
    source_headers: HeaderMap,
    variant: VariantKey,
    options: ImageOptions,
    /// The client's own headers, for serving the variant.
    client: HeaderMap,
    heuristic_max: std::time::Duration,
    epoch: u64,
    lead: Option<Lead<Stored>>,
}

impl Job {
    fn publish(&mut self, stored: Stored) {
        if let Some(lead) = self.lead.take() {
            lead.publish(stored);
        }
    }

    /// The response to send for the source response `resp`: the variant,
    /// or the source itself when it cannot be transformed.
    async fn finish(mut self, resp: Response<Body>) -> (Response<Body>, Note) {
        if resp.status() != StatusCode::OK {
            self.publish(None);
            return (resp, Note::Original(None));
        }
        let stored = self
            .shared
            .cache
            .lookup(&self.source, &self.source_headers)
            .await
            .filter(|o| {
                o.status == StatusCode::OK
                    && !o.derived
                    && o.coding == Some(Coding::Identity)
                    && Layout::of(o).is_none()
            });
        let (parts, body) = resp.into_parts();
        let bytes = match &stored {
            Some(obj) => obj.body.clone(),
            None => {
                if Coding::of_response(&parts.headers) != Some(Coding::Identity) {
                    self.publish(None);
                    return (Response::from_parts(parts, body), Note::Original(None));
                }
                match read_limited(body, self.images.max_source_bytes()).await {
                    Ok(Read::Complete(bytes)) => bytes,
                    Ok(Read::TooLarge(prefix, rest)) => {
                        self.publish(None);
                        let body = Prefixed {
                            prefix: Some(prefix),
                            rest,
                        }
                        .boxed();
                        let note = Note::Original(Some("image-too-large".into()));
                        return (Response::from_parts(parts, body), note);
                    }
                    Err(_) => {
                        self.publish(None);
                        let resp = text(StatusCode::BAD_GATEWAY, "origin response invalid\n");
                        let note =
                            Note::Variant("fwd=miss; detail=protocol".into(), Outcome::Error);
                        return (resp, note);
                    }
                }
            }
        };
        let rendered = self
            .images
            .pipeline()
            .render(bytes.clone(), self.options.clone(), self.variant.format())
            .await;
        self.images.metrics().record(bytes.len(), &rendered);
        let rendered = match rendered {
            Ok(r) => r,
            Err(refusal) => {
                self.publish(None);
                let note = Note::Original(Some(format!("image-refused-{}", refusal.reason())));
                return (Response::from_parts(parts, full(bytes)), note);
            }
        };
        let out = rendered.image.bytes;
        let now = self.shared.clock.now();
        let (obj, kept) = match &stored {
            Some(src) => {
                let obj = Arc::new(self.variant_object(&src.headers, out, src.freshness));
                let kept = self.shared.cache.store(
                    self.variant.key().clone(),
                    obj.clone(),
                    &HeaderMap::new(),
                    self.epoch,
                );
                (obj, kept)
            }
            None => {
                // Served, not kept: the cache does not hold its source.
                let cc = CacheControl::for_response(&parts.headers);
                let freshness = Freshness::compute(
                    StatusCode::OK,
                    &parts.headers,
                    &cc,
                    now,
                    now,
                    self.heuristic_max,
                );
                (
                    Arc::new(self.variant_object(&parts.headers, out, freshness)),
                    false,
                )
            }
        };
        // Unstored, its freshness holds the source's Age as served.
        let resp = respond::from_cache(&obj, &Method::GET, &self.client, now);
        let status = format!(
            "fwd=miss; ttl={}{}; detail=image-transform",
            obj.freshness.ttl_secs(now),
            if kept { "; stored" } else { "" }
        );
        self.publish(kept.then(|| obj.clone()));
        (resp, Note::Variant(status, Outcome::Miss))
    }

    /// The variant of a source with `headers`, holding `body`.
    fn variant_object(
        &self,
        headers: &HeaderMap,
        body: Bytes,
        freshness: Freshness,
    ) -> CachedObject {
        let mut headers = self.variant.headers(headers, body.len());
        // Selected by its key alone, never by Accept-Encoding.
        headers.remove(VARIANT);
        CachedObject::new(StatusCode::OK, headers, body, freshness, &HeaderMap::new())
    }
}

/// The source's fill, with the transform after its upstream response.
struct ImageExchange {
    inner: Box<dyn Exchange>,
    job: Option<Job>,
    /// How to mark what the source's exchange delivers.
    note: Note,
    vary: Vec<HeaderName>,
    shared: Arc<Shared>,
}

impl Exchange for ImageExchange {
    fn upstream_response(&mut self, resp: Response<Body>) -> BoxFuture<'_, Upstream> {
        Box::pin(async move {
            match self.inner.upstream_response(resp).await {
                Upstream::Respond(resp) => match self.job.take() {
                    Some(job) => {
                        let (resp, note) = job.finish(resp).await;
                        self.note = note;
                        Upstream::Respond(resp)
                    }
                    None => Upstream::Respond(resp),
                },
                resend @ Upstream::Resend(_) => resend,
            }
        })
    }

    fn deliver(self: Box<Self>, resp: Response<Body>, from: Delivery) -> Response<Body> {
        let ImageExchange {
            inner,
            note,
            vary,
            shared,
            ..
        } = *self;
        let mut resp = inner.deliver(resp, from);
        let note = match from {
            Delivery::Upstream => note,
            Delivery::Generated(_) => Note::Original(None),
        };
        note.apply(&shared, &mut resp, &vary);
        resp
    }
}
