//! Image variants served from the cache: what a server sets up so the
//! cache layer answers image requests with transformed variants.
//!
//! A server that serves images makes one [`Images`] (the worker pool, the
//! budgets and the metrics) and hands it to the layer in
//! [`crate::layer::LayerSettings::images`]. Before a request reaches the
//! layer, the server calls [`Images::split`] on it:
//!
//! - a `GET` or `HEAD` whose query has image parameters loses them from its
//!   target, so the origin is asked for the source image and the source is
//!   cached under its own URL, shared with plain requests for it;
//! - the options read from them go into the request's extensions as an
//!   [`ImageRequest`], which is how the layer knows to answer with a
//!   variant;
//! - options that do not validate are an error the server answers with
//!   `400`.
//!
//! The layer then serves the variant from the store, or makes it from the
//! source and stores it under its [`super::key::VariantKey`]; see
//! [`crate::layer`] for that path.

use std::fmt;
use std::sync::Arc;

use http::uri::PathAndQuery;
use http::{Method, Request, Uri};

use super::encode::EncodeConfig;
use super::metrics::ImageMetrics;
use super::options::{ImageOptions, Limits, OptionError, origin_query};
use super::pipeline::{Budget, Pipeline, PoolConfig};

/// How images are transformed and how large a source may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageSettings {
    pub pool: PoolConfig,
    pub budget: Budget,
    pub limits: Limits,
    pub encoder: EncodeConfig,
    /// The largest source body read for a transform when the source is
    /// not in the store (one the origin does not let the cache keep, or
    /// one too large to keep whole). A larger one is served as it is.
    pub max_source_bytes: usize,
}

impl Default for ImageSettings {
    /// The pipeline's defaults, and sources of up to 32 MiB.
    fn default() -> Self {
        ImageSettings {
            pool: PoolConfig::default(),
            budget: Budget::default(),
            limits: Limits::default(),
            encoder: EncodeConfig::default(),
            max_source_bytes: 32 << 20,
        }
    }
}

/// The image pipeline as the cache layer uses it: the worker pool and its
/// budgets, and the metrics every transform is recorded in.
pub struct Images {
    pipeline: Pipeline,
    metrics: Arc<ImageMetrics>,
    max_source_bytes: usize,
}

impl fmt::Debug for Images {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Images")
            .field("pipeline", &self.pipeline)
            .field("max_source_bytes", &self.max_source_bytes)
            .finish()
    }
}

/// The image options of a request whose target [`Images::split`] took them
/// out of, in its extensions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageRequest {
    pub options: ImageOptions,
}

impl Images {
    /// A worker pool with `settings`, recording into `metrics`.
    pub fn new(settings: ImageSettings, metrics: Arc<ImageMetrics>) -> Images {
        Images {
            pipeline: Pipeline::with_encoder(
                settings.pool,
                settings.budget,
                settings.limits,
                settings.encoder,
            ),
            metrics,
            max_source_bytes: settings.max_source_bytes,
        }
    }

    pub fn pipeline(&self) -> &Pipeline {
        &self.pipeline
    }

    pub fn metrics(&self) -> &Arc<ImageMetrics> {
        &self.metrics
    }

    pub fn max_source_bytes(&self) -> usize {
        self.max_source_bytes
    }

    /// Takes the image parameters out of a `GET` or `HEAD` request's
    /// target and puts the options they give in its extensions as an
    /// [`ImageRequest`]. Returns the options, or `None` when the request is
    /// not for an image variant and is left as it was. An error is a
    /// parameter that does not validate; the request is then unchanged.
    pub fn split<B>(&self, req: &mut Request<B>) -> Result<Option<ImageOptions>, OptionError> {
        if !matches!(*req.method(), Method::GET | Method::HEAD) {
            return Ok(None);
        }
        let Some(query) = req.uri().query() else {
            return Ok(None);
        };
        let Some(options) = ImageOptions::parse(query, req.headers(), self.pipeline.limits())?
        else {
            return Ok(None);
        };
        let kept = origin_query(query);
        let path = req.uri().path();
        let target = if kept.is_empty() {
            path.to_owned()
        } else {
            format!("{path}?{kept}")
        };
        let mut parts = req.uri().clone().into_parts();
        // Pairs of a valid query, joined by `&`, after a valid path.
        parts.path_and_query =
            Some(PathAndQuery::try_from(target).expect("a part of a valid request target"));
        *req.uri_mut() = Uri::from_parts(parts).expect("only the target changed");
        req.extensions_mut().insert(ImageRequest {
            options: options.clone(),
        });
        Ok(Some(options))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderValue;
    use http::header::ACCEPT;

    fn images() -> Images {
        Images::new(ImageSettings::default(), Arc::default())
    }

    fn request(method: Method, uri: &str) -> Request<()> {
        let mut req = Request::new(());
        *req.method_mut() = method;
        *req.uri_mut() = uri.parse().unwrap();
        req
    }

    #[test]
    fn split_takes_the_image_parameters_out_of_the_target() {
        let images = images();
        let mut req = request(Method::GET, "/a.jpg?v=3&width=400&dpr=2&format=auto&x");
        req.headers_mut()
            .insert(ACCEPT, HeaderValue::from_static("image/webp"));
        let options = images.split(&mut req).unwrap().unwrap();
        assert_eq!(options.width(), Some(800));
        assert_eq!(req.uri(), "/a.jpg?v=3&x");
        let ext = req.extensions().get::<ImageRequest>().unwrap();
        assert_eq!(ext.options, options);

        let mut req = request(Method::HEAD, "http://example.com/a.jpg?height=10");
        assert!(images.split(&mut req).unwrap().is_some());
        assert_eq!(req.uri(), "http://example.com/a.jpg");
        assert_eq!(req.uri().host(), Some("example.com"));
    }

    #[test]
    fn split_leaves_other_requests_alone() {
        let images = images();
        for (method, uri) in [
            (Method::GET, "/a.jpg"),
            (Method::GET, "/a.jpg?v=1"),
            (Method::POST, "/a.jpg?width=10"),
        ] {
            let mut req = request(method, uri);
            assert_eq!(images.split(&mut req).unwrap(), None, "{uri}");
            assert_eq!(req.uri(), uri);
            assert!(req.extensions().get::<ImageRequest>().is_none());
        }
    }

    #[test]
    fn split_refuses_invalid_options_and_leaves_the_request() {
        let images = images();
        for uri in [
            "/a.jpg?width=abc",
            "/a.jpg?width=0",
            "/a.jpg?width=1&width=2",
        ] {
            let mut req = request(Method::GET, uri);
            assert!(images.split(&mut req).is_err(), "{uri}");
            assert_eq!(req.uri(), uri);
            assert!(req.extensions().get::<ImageRequest>().is_none());
        }
        // The pipeline's limits apply.
        let small = Images::new(
            ImageSettings {
                limits: Limits {
                    max_dimension: 100,
                    ..Limits::default()
                },
                ..ImageSettings::default()
            },
            Arc::default(),
        );
        assert!(
            small
                .split(&mut request(Method::GET, "/a?width=101"))
                .is_err()
        );
        assert_eq!(small.max_source_bytes(), 32 << 20);
        assert!(format!("{small:?}").contains("max_source_bytes"));
    }
}
