//! Where a transformed image is cached: one key per distinct output, and a
//! tag on every output that ties it to its source, so purging the source
//! purges every size and format made from it.
//!
//! The source is cached under its own URL without the image parameters
//! ([`source_key`]), as an ordinary response. A variant is cached under
//! the source's key followed by a unit separator and the transform it
//! applies ([`VariantKey`]): `example.com/a.jpg\u{1f}image?width=800&format=avif&quality=60`.
//! The separator cannot appear in a request target, so no URL a client
//! sends names a variant's key, and the variant's key always starts with
//! its source's, so [`source_of`] reads the source back from it.
//!
//! The transform is written with everything resolved, so requests that ask
//! for the same bytes share one stored variant:
//!
//! - sizes are in device pixels, so `width=400&dpr=2` and `width=800` are
//!   the same variant;
//! - the format is the one negotiated, so `format=auto` from a browser that
//!   accepts AVIF and an explicit `format=avif` are the same variant;
//! - the quality is the one the encoder uses, so an absent `quality` and
//!   the format's default quality are the same variant, and changing a
//!   default quality starts new variants instead of serving the old ones.
//!
//! Because a variant's key already names everything its response varies
//! on, it is stored without `Vary` ([`variant_headers`]): one entry per key
//! that every request mapping to the key finds. The response sent to a
//! client still carries the `Vary` that [`ImageOptions::vary`] lists.
//!
//! Every variant carries the surrogate key [`variant_tag`] of its source,
//! besides the source's own surrogate keys. [`crate::store::Cache::purge`]
//! adds that tag to every URL it purges, the way it adds the slice tag of a
//! large object, so a purge of the source URL, on this node or sent from
//! another, removes its variants from both tiers, and a transform still
//! running when the purge lands finds the purge in the log and does not
//! keep its result. A purge by one of the source's surrogate keys removes
//! the variants too, as they carry the same keys.

use std::borrow::Cow;
use std::fmt::Write as _;

use http::Uri;
use http::header::{self, HeaderMap, HeaderValue};
use sha2::{Digest, Sha256};

use super::options::{Fit, Format, ImageOptions, origin_query};
use crate::object::{Key, SURROGATE_KEY, primary_key};

/// What separates a source's key from the transform in a variant's key.
const SEPARATOR: char = '\u{1f}';

/// The marker after the separator, so a variant key is told apart from the
/// other keys the cache derives from a URL, such as a large object's
/// slices.
const MARKER: &str = "image?";

/// The prefix of every variant tag.
pub const TAG_PREFIX: &str = "edgefront-images-";

/// The key the source of an image request is cached under: the request's
/// primary key with the image parameters taken out of its query, and the
/// `?` dropped when nothing is left. A key with no image parameter is
/// returned as it is, so the source shares its entry with plain requests
/// for the same URL. `None` when the request names no host.
pub fn source_key(uri: &Uri, headers: &HeaderMap) -> Option<Key> {
    let key = primary_key(uri, headers)?;
    Some(match strip_image_params(&key) {
        Cow::Borrowed(_) => key,
        Cow::Owned(stripped) => stripped.into(),
    })
}

/// A primary key without the image parameters in its query. The host and
/// the path never hold a `?`, so the first one starts the query.
fn strip_image_params(key: &str) -> Cow<'_, str> {
    let Some((base, query)) = key.split_once('?') else {
        return Cow::Borrowed(key);
    };
    let kept = origin_query(query);
    if kept.len() == query.len() {
        return Cow::Borrowed(key);
    }
    if kept.is_empty() {
        Cow::Owned(base.to_owned())
    } else {
        Cow::Owned(format!("{base}?{kept}"))
    }
}

/// The surrogate key every variant of the source cached under `source`
/// carries: a hash, so any key makes a valid, short tag.
pub fn variant_tag(source: &str) -> String {
    let digest = Sha256::digest(source.as_bytes());
    let mut tag = String::with_capacity(TAG_PREFIX.len() + 24);
    tag.push_str(TAG_PREFIX);
    for b in &digest[..12] {
        let _ = write!(tag, "{b:02x}");
    }
    tag
}

/// The source key a variant key was built from, or `None` when `key` is
/// not a variant's.
pub fn source_of(key: &str) -> Option<&str> {
    let (source, rest) = key.split_once(SEPARATOR)?;
    rest.starts_with(MARKER).then_some(source)
}

/// The key one output of one source is cached under.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VariantKey {
    key: Key,
    source_len: usize,
    format: Format,
}

impl VariantKey {
    /// The key for `options` applied to the source cached under `source`,
    /// encoded as `format` at `quality`: the format negotiated for the
    /// request and the quality the encoder will use, the request's or the
    /// format's default. A quality outside 1 to 100 is clamped, as the
    /// encoder clamps it.
    pub fn new(source: &str, options: &ImageOptions, format: Format, quality: u8) -> VariantKey {
        let mut key = String::with_capacity(source.len() + 64);
        key.push_str(source);
        key.push(SEPARATOR);
        key.push_str(MARKER);
        if let Some(w) = options.width() {
            let _ = write!(key, "width={w}&");
        }
        if let Some(h) = options.height() {
            let _ = write!(key, "height={h}&");
        }
        if options.fit() != Fit::default() {
            let _ = write!(key, "fit={}&", options.fit().as_str());
        }
        let _ = write!(
            key,
            "format={}&quality={}",
            format.as_str(),
            quality.clamp(1, 100)
        );
        VariantKey {
            key: key.into(),
            source_len: source.len(),
            format,
        }
    }

    /// The key for a request with these options, with the format
    /// negotiated from its `Accept` and the quality resolved against the
    /// encoder's defaults.
    #[cfg(feature = "images")]
    pub fn resolve(
        source: &str,
        options: &ImageOptions,
        headers: &HeaderMap,
        encoder: &super::encode::EncodeConfig,
    ) -> VariantKey {
        let format = super::encode::negotiate(options.format(), headers);
        let quality = options
            .quality()
            .unwrap_or_else(|| encoder.qualities.of(format));
        VariantKey::new(source, options, format, quality)
    }

    /// The key the variant is stored under.
    pub fn key(&self) -> &Key {
        &self.key
    }

    /// The key of the source it is made from.
    pub fn source(&self) -> &str {
        &self.key[..self.source_len]
    }

    /// The format it is encoded in.
    pub fn format(&self) -> Format {
        self.format
    }

    /// The surrogate key it is stored with, shared by every variant of its
    /// source.
    pub fn tag(&self) -> String {
        variant_tag(self.source())
    }

    /// The transform part of the key, after the marker: the canonical
    /// options with the format and quality resolved.
    pub fn transform(&self) -> &str {
        &self.key[self.source_len + SEPARATOR.len_utf8() + MARKER.len()..]
    }

    /// The headers a variant of `source_headers` is stored with, for an
    /// encoded body of `len` bytes:
    ///
    /// - `Content-Type` is the format's and `Content-Length` the body's;
    ///   `Content-Encoding`, `Content-Range`, `Content-MD5` and `Digest`,
    ///   which describe the source's bytes, are dropped, as is
    ///   `Accept-Ranges`.
    /// - `Vary` is dropped: the key names everything the variant varies on.
    /// - A source `ETag` becomes a weak tag hashed from it and the
    ///   transform, so a client revalidates a variant against the source it
    ///   was made from, and two variants of one source never share one.
    ///   The encoders can change their bytes between versions for the same
    ///   options, so the tag is weak.
    /// - The variant tag is added to the surrogate keys, after the
    ///   source's own.
    ///
    /// Everything else, the caching headers and `Last-Modified` among
    /// them, is the source's, so a variant expires with its source.
    pub fn headers(&self, source_headers: &HeaderMap, len: usize) -> HeaderMap {
        variant_headers(source_headers, self, len)
    }
}

/// [`VariantKey::headers`].
pub fn variant_headers(source_headers: &HeaderMap, variant: &VariantKey, len: usize) -> HeaderMap {
    let mut out = source_headers.clone();
    for name in [
        header::CONTENT_ENCODING,
        header::CONTENT_RANGE,
        header::ACCEPT_RANGES,
        header::VARY,
        header::ETAG,
    ] {
        out.remove(name);
    }
    out.remove("content-md5");
    out.remove("digest");
    out.remove("repr-digest");
    out.remove("content-digest");
    out.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(variant.format.media_type()),
    );
    out.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    if let Some(etag) = source_headers.get(header::ETAG) {
        out.insert(header::ETAG, variant_etag(etag, variant.transform()));
    }

    let tag = variant.tag();
    let mut keys = String::new();
    for line in source_headers.get_all(SURROGATE_KEY) {
        if let Ok(text) = line.to_str() {
            for t in text.split_ascii_whitespace() {
                if t != tag {
                    keys.push_str(t);
                    keys.push(' ');
                }
            }
        }
    }
    keys.push_str(&tag);
    out.remove(SURROGATE_KEY);
    // Only visible ASCII and spaces were kept, so the value is valid.
    out.insert(
        SURROGATE_KEY,
        HeaderValue::from_str(&keys).expect("surrogate keys are visible ASCII"),
    );
    out
}

/// A weak entity tag hashed from the source's tag and the transform.
fn variant_etag(source: &HeaderValue, transform: &str) -> HeaderValue {
    let mut h = Sha256::new();
    h.update(source.as_bytes());
    h.update([0x1f]);
    h.update(transform.as_bytes());
    let digest = h.finalize();
    let mut tag = String::with_capacity(36);
    tag.push_str("W/\"");
    for b in &digest[..16] {
        let _ = write!(tag, "{b:02x}");
    }
    tag.push('"');
    HeaderValue::from_str(&tag).expect("hex is a valid header value")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::media::image::options::Limits;
    use crate::object::surrogate_keys;

    fn opts(query: &str) -> ImageOptions {
        opts_with(query, &HeaderMap::new())
    }

    fn opts_with(query: &str, headers: &HeaderMap) -> ImageOptions {
        ImageOptions::parse(query, headers, &Limits::default())
            .unwrap()
            .unwrap()
    }

    fn hm(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (n, v) in pairs {
            h.append(*n, HeaderValue::from_static(v));
        }
        h
    }

    fn src(uri: &str) -> Key {
        source_key(&uri.parse().unwrap(), &HeaderMap::new()).unwrap()
    }

    #[test]
    fn source_keys_drop_the_image_parameters() {
        assert_eq!(
            &*src("http://Example.com/a.jpg?width=800"),
            "example.com/a.jpg"
        );
        assert_eq!(
            &*src("http://example.com/a.jpg?v=3&width=800&format=avif&dpr=2"),
            "example.com/a.jpg?v=3"
        );
        assert_eq!(
            &*src("http://example.com/a.jpg?width=1&v=3&fit=cover&b"),
            "example.com/a.jpg?v=3&b"
        );
        // Nothing to strip: the primary key itself.
        assert_eq!(
            &*src("http://example.com/a.jpg?v=3"),
            "example.com/a.jpg?v=3"
        );
        assert_eq!(&*src("http://example.com/a.jpg"), "example.com/a.jpg");
        // A query with no image parameter is left as it is, empty or not,
        // so the source shares its entry with plain requests for the URL.
        assert_eq!(&*src("http://example.com/a.jpg?"), "example.com/a.jpg?");
        assert_eq!(
            &*src("http://example.com/a.jpg?&width=8"),
            "example.com/a.jpg"
        );
        // The Host header names the host, as for any primary key.
        let uri: Uri = "/a.jpg?quality=50".parse().unwrap();
        let k = source_key(&uri, &hm(&[("host", "IMG.example")])).unwrap();
        assert_eq!(&*k, "img.example/a.jpg");
        assert!(source_key(&uri, &HeaderMap::new()).is_none());
    }

    #[test]
    fn the_same_output_has_one_key() {
        let s = "example.com/a.jpg";
        let k = |q: &str, f: Format, quality: u8| VariantKey::new(s, &opts(q), f, quality);
        let a = k("width=800&format=avif", Format::Avif, 60);
        assert_eq!(
            a.key().len(),
            s.len() + 1 + "image?width=800&format=avif&quality=60".len()
        );
        assert_eq!(a.transform(), "width=800&format=avif&quality=60");
        assert_eq!(a.source(), s);
        assert_eq!(a.format(), Format::Avif);
        assert_eq!(source_of(a.key()), Some(s));
        // Device pixels, the negotiated format and the resolved quality.
        assert_eq!(k("width=400&dpr=2&format=avif", Format::Avif, 60), a);
        assert_eq!(k("width=800", Format::Avif, 60), a);
        assert_eq!(
            k("width=800&quality=60&fit=scale-down", Format::Avif, 60),
            a
        );
        assert_eq!(k("width=800&format=AVIF", Format::Avif, 60), a);
        // Anything that changes the bytes changes the key.
        for other in [
            k("width=801", Format::Avif, 60),
            k("width=800", Format::Webp, 60),
            k("width=800", Format::Avif, 61),
            k("width=800&fit=contain", Format::Avif, 60),
            k("width=800&height=600", Format::Avif, 60),
            k("height=800", Format::Avif, 60),
            VariantKey::new("example.com/b.jpg", &opts("width=800"), Format::Avif, 60),
        ] {
            assert_ne!(other.key(), a.key());
        }
        let full = k("width=10&height=20&fit=cover&quality=5", Format::Jpeg, 5);
        assert_eq!(
            full.transform(),
            "width=10&height=20&fit=cover&format=jpeg&quality=5"
        );
        // Out-of-range qualities are clamped as the encoder clamps them.
        assert_eq!(k("width=8", Format::Webp, 0), k("width=8", Format::Webp, 1));
        assert_eq!(
            k("width=8", Format::Webp, 255),
            k("width=8", Format::Webp, 100)
        );
    }

    #[test]
    fn variant_keys_are_never_request_keys() {
        let v = VariantKey::new("example.com/a.jpg", &opts("width=8"), Format::Jpeg, 85);
        // No request target can hold the separator.
        assert!(v.key().parse::<Uri>().is_err());
        assert!(format!("http://{}", v.key()).parse::<Uri>().is_err());
        assert_eq!(source_of("example.com/a.jpg"), None);
        assert_eq!(source_of("example.com/a.jpg\u{1f}slice=0"), None);
        assert_eq!(
            source_of(&crate::slice::slice_key("example.com/a.jpg", 3)),
            None
        );
        // A source whose own key has a query keeps it.
        let q = VariantKey::new("example.com/a.jpg?v=2", &opts("width=8"), Format::Jpeg, 85);
        assert_eq!(source_of(q.key()), Some("example.com/a.jpg?v=2"));
        assert_eq!(q.tag(), variant_tag("example.com/a.jpg?v=2"));
        assert_ne!(q.tag(), v.tag());
    }

    #[test]
    fn variant_tags_are_short_valid_surrogate_keys() {
        let long = "h/".to_string() + &"x".repeat(10_000);
        for source in ["h/a", "h/a?b=c d", long.as_str(), ""] {
            let tag = variant_tag(source);
            assert!(tag.starts_with(TAG_PREFIX));
            assert_eq!(tag.len(), TAG_PREFIX.len() + 24);
            assert!(crate::object::valid_tag(&tag));
        }
        assert_ne!(variant_tag("h/a"), variant_tag("h/b"));
        assert_ne!(variant_tag("h/a"), crate::slice::slice_tag("h/a"));
        let v = VariantKey::new("h/a", &opts("width=8"), Format::Webp, 80);
        let w = VariantKey::new("h/a", &opts("width=9"), Format::Avif, 60);
        assert_eq!(v.tag(), w.tag());
        assert_eq!(v.tag(), variant_tag("h/a"));
    }

    #[test]
    fn variants_are_stored_without_the_source_framing() {
        let source = hm(&[
            ("content-type", "image/jpeg"),
            ("content-length", "123456"),
            ("content-encoding", "identity"),
            ("content-range", "bytes 0-9/10"),
            ("accept-ranges", "bytes"),
            ("vary", "accept-encoding"),
            ("etag", "\"abc\""),
            ("content-md5", "x"),
            ("digest", "sha-256=x"),
            ("repr-digest", "sha-256=:x:"),
            ("content-digest", "sha-256=:x:"),
            ("cache-control", "max-age=600"),
            ("last-modified", "Tue, 01 Dec 2026 00:00:00 GMT"),
            ("surrogate-key", "product-1  hero"),
            ("surrogate-key", "images"),
        ]);
        let v = VariantKey::new("h/a.jpg", &opts("width=800"), Format::Webp, 80);
        let out = v.headers(&source, 4321);
        assert_eq!(out["content-type"], "image/webp");
        assert_eq!(out["content-length"], "4321");
        for gone in [
            "content-encoding",
            "content-range",
            "accept-ranges",
            "vary",
            "content-md5",
            "digest",
            "repr-digest",
            "content-digest",
        ] {
            assert!(out.get(gone).is_none(), "{gone}");
        }
        assert_eq!(out["cache-control"], "max-age=600");
        assert_eq!(out["last-modified"], "Tue, 01 Dec 2026 00:00:00 GMT");
        let tags: Vec<String> = surrogate_keys(&out).iter().map(|t| t.to_string()).collect();
        assert_eq!(tags, ["product-1", "hero", "images", v.tag().as_str()]);
        assert_eq!(out.get_all("surrogate-key").iter().count(), 1);

        let etag = out["etag"].to_str().unwrap().to_owned();
        assert!(etag.starts_with("W/\"") && etag.ends_with('"') && etag.len() == 36);
        // Another variant, or another source tag, gives another validator;
        // the same ones give the same.
        let w = VariantKey::new("h/a.jpg", &opts("width=800"), Format::Avif, 60);
        assert_ne!(w.headers(&source, 1)["etag"], out["etag"]);
        assert_eq!(v.headers(&source, 1)["etag"], out["etag"]);
        let mut changed = source.clone();
        changed.insert("etag", HeaderValue::from_static("\"abd\""));
        assert_ne!(v.headers(&changed, 1)["etag"], out["etag"]);

        // A bare source: no validator is made up, and the tag is the only
        // surrogate key, written once even when the source already had it.
        let bare = v.headers(&HeaderMap::new(), 0);
        assert!(bare.get("etag").is_none());
        assert_eq!(bare["surrogate-key"], v.tag().as_str());
        assert_eq!(bare["content-length"], "0");
        let again = v.headers(&bare, 0);
        assert_eq!(again["surrogate-key"], v.tag().as_str());
    }

    #[cfg(feature = "images")]
    #[test]
    fn resolve_negotiates_the_format_and_the_quality() {
        use super::super::encode::EncodeConfig;
        let config = EncodeConfig::default();
        let s = "h/a.jpg";
        let avif = hm(&[("accept", "image/avif,image/webp,*/*")]);
        let webp = hm(&[("accept", "image/webp,*/*")]);
        let plain = hm(&[("accept", "*/*")]);
        let r = |q: &str, h: &HeaderMap| VariantKey::resolve(s, &opts_with(q, h), h, &config);

        let auto = r("width=800", &avif);
        assert_eq!(auto.format(), Format::Avif);
        assert_eq!(auto.transform(), "width=800&format=avif&quality=60");
        // An explicit format and the default quality are the same variant.
        assert_eq!(r("width=800&format=avif&quality=60", &plain), auto);
        assert_eq!(
            r("width=800", &webp).transform(),
            "width=800&format=webp&quality=80"
        );
        assert_eq!(
            r("width=800", &plain).transform(),
            "width=800&format=jpeg&quality=85"
        );
        // A named format wins over Accept, and a named quality over the
        // default.
        assert_eq!(
            r("width=800&format=jpeg&quality=40", &avif).transform(),
            "width=800&format=jpeg&quality=40"
        );
        // Width hints resolve to device pixels before the key is made.
        let hinted = hm(&[("accept", "image/avif"), ("sec-ch-width", "800")]);
        assert_eq!(r("width=auto", &hinted), auto);
    }
}
