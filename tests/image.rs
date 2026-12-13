//! Image variants (W09) through the node's proxy, in front of an origin
//! that serves the fixtures in tests/fixtures/images (made by gen.py there:
//! three photo-like JPEGs at quality 90 and an RGBA PNG).
//!
//! - negotiation: the format follows `Accept` for `format=auto`, every
//!   variant is transformed once and then a hit, and the source is fetched
//!   once and shared with plain requests for it;
//! - size: WebP at the lowest quality that keeps SSIM 0.95 against the
//!   source is at least 25% smaller than the source JPEG, and than a JPEG
//!   re-encoded to the same SSIM, image by image;
//! - budgets: a transform over its CPU budget and a source over 50
//!   megapixels are refused, and the original is served;
//! - purge: purging the source, by URL or surrogate key, removes every
//!   variant made from it.

mod common;

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use common::{Harness, TestOrigin, closed_port, handler, harness, reply};
use edgefront_cache::media::image::options::Format;
use edgefront_cache::media::image::pipeline::Budget;
use edgefront_cache::media::image::serve::ImageSettings;
use edgefront_cache::purge::PurgeTarget;
use http::{HeaderMap, StatusCode};
use http_body_util::{BodyExt, Full};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/images");
const PHOTOS: [&str; 3] = ["landscape.jpg", "city.jpg", "macro.jpg"];
const BROWSER: &str = "image/avif,image/webp,image/apng,image/*,*/*;q=0.8";

fn fixture(name: &str) -> Bytes {
    Bytes::from(std::fs::read(format!("{FIXTURES}/{name}")).unwrap())
}

/// A PNG whose header says 8,000 x 6,400 (51.2 megapixels), over the
/// default budget of 50; its pixels are never read.
fn huge_png() -> Bytes {
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = crc32(&out[start..]);
        out.extend_from_slice(&crc.to_be_bytes());
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&8000u32.to_be_bytes());
    ihdr.extend_from_slice(&6400u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    // An empty zlib stream: truncated data a decoder would reject later.
    chunk(
        &mut out,
        b"IDAT",
        &[0x78, 0x9c, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01],
    );
    chunk(&mut out, b"IEND", &[]);
    Bytes::from(out)
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// The origin: the fixtures, cacheable for five minutes with surrogate key
/// `product`, plus a few sources that are not.
async fn origin() -> TestOrigin {
    TestOrigin::start(handler(|parts, _| {
        let path = parts.uri.path().trim_start_matches('/');
        let cacheable = [
            ("cache-control", "max-age=300"),
            ("etag", "\"src-1\""),
            ("surrogate-key", "product"),
        ];
        match path {
            "landscape.jpg" | "city.jpg" | "macro.jpg" => reply(
                200,
                &[&cacheable[..], &[("content-type", "image/jpeg")]].concat(),
                fixture(path),
            ),
            "logo.png" => reply(
                200,
                &[&cacheable[..], &[("content-type", "image/png")]].concat(),
                fixture(path),
            ),
            "huge.png" => reply(
                200,
                &[
                    ("cache-control", "max-age=300"),
                    ("content-type", "image/png"),
                ],
                huge_png(),
            ),
            "private.jpg" => reply(
                200,
                &[
                    ("cache-control", "no-store"),
                    ("content-type", "image/jpeg"),
                ],
                fixture("macro.jpg"),
            ),
            "stale.jpg" => reply(
                200,
                &[
                    ("cache-control", "max-age=1, stale-while-revalidate=600"),
                    ("content-type", "image/jpeg"),
                ],
                fixture("macro.jpg"),
            ),
            "notes.txt" => reply(
                200,
                &[
                    ("cache-control", "max-age=300"),
                    ("content-type", "text/plain"),
                ],
                "not an image\n",
            ),
            _ => reply(404, &[("cache-control", "max-age=300")], "no such image\n"),
        }
    }))
    .await
}

/// A generous CPU budget, so the tests' outcomes do not depend on how fast
/// a debug or instrumented build runs; the budget test sets its own.
fn settings() -> ImageSettings {
    ImageSettings {
        budget: Budget {
            cpu: Duration::from_secs(60),
            ..Budget::default()
        },
        ..ImageSettings::default()
    }
}

fn node(origin: &TestOrigin, images: ImageSettings) -> Harness {
    harness(&[origin.addr], move |_, s| s.images = Some(images))
}

fn transforms(h: &Harness) -> u64 {
    h.proxy.metrics.images.transforms_total()
}

fn refusals(h: &Harness, reason: &str) -> u64 {
    h.proxy.metrics.images.refusals(reason)
}

/// The width and height an AVIF file declares in its `ispe` property.
fn avif_size(bytes: &[u8]) -> (u32, u32) {
    let at = bytes
        .windows(4)
        .position(|w| w == b"ispe")
        .expect("an ispe box");
    let be = |i: usize| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap());
    (be(at + 8), be(at + 12))
}

fn vary(got: &common::Got) -> Vec<String> {
    got.headers
        .get_all("vary")
        .iter()
        .flat_map(|v| v.to_str().unwrap().split(','))
        .map(|v| v.trim().to_ascii_lowercase())
        .collect()
}

#[tokio::test]
async fn avif_at_800_is_returned_and_cached_and_the_second_request_is_a_hit_without_a_decode() {
    let origin = origin().await;
    let h = node(&origin, settings());

    let first = h
        .get("/landscape.jpg?width=800", &[("accept", BROWSER)])
        .await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.header("content-type"), "image/avif");
    assert_eq!(first.header("content-length"), first.body.len().to_string());
    // 1,600 x 1,067 scaled to 800 wide keeps its shape.
    assert_eq!(avif_size(&first.body), (800, 534));
    let status = first.cache_status();
    assert!(status.starts_with("test-node; fwd=miss"), "{status}");
    assert!(status.contains("; stored") && status.ends_with("detail=image-transform"));
    assert_eq!(vary(&first), ["accept"]);
    assert!(first.header("etag").starts_with("W/\""));
    assert!(first.header("surrogate-key").is_empty());
    assert_eq!(h.proxy.metrics.images.transforms(Format::Avif), 1);
    // The origin saw the source's URL, without the image parameters.
    assert_eq!(origin.hits(), 1);
    assert_eq!(origin.last().uri, "/landscape.jpg");

    let second = h
        .get("/landscape.jpg?width=800", &[("accept", BROWSER)])
        .await;
    assert_eq!(second.body, first.body);
    assert!(
        second.cache_status().starts_with("test-node; hit; ttl="),
        "{}",
        second.cache_status()
    );
    assert_eq!(vary(&second), ["accept"]);
    assert_eq!(transforms(&h), 1, "a hit makes no transform");
    assert_eq!(origin.hits(), 1);

    // The same output asked for another way is the same variant.
    for (target, accept) in [
        ("/landscape.jpg?format=avif&width=800", "image/jpeg"),
        ("/landscape.jpg?width=400&dpr=2", "image/avif"),
        ("/landscape.jpg?width=800&quality=60", BROWSER),
    ] {
        let got = h.get(target, &[("accept", accept)]).await;
        assert_eq!(got.body, first.body, "{target}");
        assert!(got.cache_status().contains("; hit;"), "{target}");
    }
    assert_eq!(transforms(&h), 1);
    // A plain request for the source shares its stored copy.
    let plain = h.get("/landscape.jpg", &[]).await;
    assert_eq!(plain.body, fixture("landscape.jpg"));
    assert!(plain.cache_status().contains("hit"));
    assert_eq!(origin.hits(), 1);
}

#[tokio::test]
async fn the_format_follows_accept_and_each_variant_is_made_once() {
    let origin = origin().await;
    let h = node(&origin, settings());
    let cases = [
        (Some(BROWSER), "image/avif"),
        (Some("image/webp,image/*;q=0.8"), "image/webp"),
        (Some("image/avif;q=0.5, image/webp"), "image/webp"),
        (Some("image/jpeg"), "image/jpeg"),
        (Some("*/*"), "image/jpeg"),
        (None, "image/jpeg"),
    ];
    for round in 0..2 {
        for (accept, want) in cases {
            let headers: Vec<(&str, &str)> = accept.map(|a| ("accept", a)).into_iter().collect();
            let got = h.get("/city.jpg?width=320&fit=scale-down", &headers).await;
            assert_eq!(got.status, StatusCode::OK);
            assert_eq!(got.header("content-type"), want, "{accept:?}");
            assert_eq!(vary(&got), ["accept"]);
            if round == 1 {
                assert!(got.cache_status().contains("; hit;"), "{accept:?}");
            }
            if want != "image/avif" {
                let img = image::load_from_memory(&got.body).unwrap();
                assert_eq!((img.width(), img.height()), (320, 427));
            }
        }
    }
    // AVIF, WebP and JPEG: three variants, each made once.
    assert_eq!(transforms(&h), 3);
    for f in Format::ALL {
        assert_eq!(h.proxy.metrics.images.transforms(f), 1, "{f:?}");
    }
    assert_eq!(origin.hits(), 1);
    assert!(h.proxy.metrics.images.saved_bytes() > 0);

    // A named format does not depend on Accept, so it does not vary on it.
    let named = h
        .get(
            "/city.jpg?width=320&format=webp",
            &[("accept", "image/jpeg")],
        )
        .await;
    assert_eq!(named.header("content-type"), "image/webp");
    assert!(vary(&named).is_empty());
    assert!(
        named.cache_status().contains("; hit;"),
        "the auto WebP variant"
    );
    // Client hints resolve the width and are varied on.
    let hinted = h
        .get(
            "/city.jpg?width=auto&format=jpeg",
            &[("sec-ch-width", "200")],
        )
        .await;
    let img = image::load_from_memory(&hinted.body).unwrap();
    assert_eq!(img.width(), 200);
    assert!(vary(&hinted).iter().any(|v| v == "sec-ch-width"));
}

/// Summed-area tables, one per function of a pixel pair, of two `width` x
/// `height` planes, each with a zero row and column in front.
fn tables<const N: usize>(
    a: &[f32],
    b: &[f32],
    width: usize,
    height: usize,
    f: fn(f32, f32) -> [f32; N],
) -> [Vec<f64>; N] {
    let stride = width + 1;
    let mut t: [Vec<f64>; N] = std::array::from_fn(|_| vec![0f64; stride * (height + 1)]);
    for y in 0..height {
        let mut row = [0f64; N];
        let (src, above, here) = (y * width, y * stride, (y + 1) * stride);
        for x in 0..width {
            let v = f(a[src + x], b[src + x]);
            for i in 0..N {
                row[i] += f64::from(v[i]);
                t[i][here + x + 1] = t[i][above + x + 1] + row[i];
            }
        }
    }
    t
}

/// A source's luma plane and its tables, to measure outputs against.
struct Reference {
    luma: Vec<f32>,
    width: usize,
    height: usize,
    /// Sums of x and x².
    tables: [Vec<f64>; 2],
}

impl Reference {
    fn new(bytes: &[u8]) -> Reference {
        let (luma, width, height) = luma(bytes);
        let tables = tables(&luma, &luma, width, height, |x, _| [x, x * x]);
        Reference {
            luma,
            width,
            height,
            tables,
        }
    }

    /// Mean SSIM of `other` against the reference, over 8 x 8 windows
    /// every 4 pixels, with the usual constants for 8-bit samples.
    fn ssim(&self, other: &[u8]) -> f64 {
        let (b, w, h) = luma(other);
        assert_eq!((w, h), (self.width, self.height));
        let [ty, tyy, txy] = tables(&self.luma, &b, w, h, |x, y| [y, y * y, x * y]);
        let [tx, txx] = &self.tables;
        let all = [tx, &ty, txx, &tyy, &txy];
        const WIN: usize = 8;
        let stride = w + 1;
        let n = (WIN * WIN) as f64;
        let (c1, c2) = ((0.01f64 * 255.0).powi(2), (0.03f64 * 255.0).powi(2));
        let (mut total, mut count) = (0.0, 0usize);
        let mut sums = [0f64; 5];
        for y in (0..=h - WIN).step_by(4) {
            let (top, bottom) = (y * stride, (y + WIN) * stride);
            for x in (0..=w - WIN).step_by(4) {
                for (s, t) in sums.iter_mut().zip(all) {
                    *s = t[bottom + x + WIN] - t[top + x + WIN] - t[bottom + x] + t[top + x];
                }
                let [sx, sy, sxx, syy, sxy] = sums;
                let (mx, my) = (sx / n, sy / n);
                let (vx, vy) = (sxx / n - mx * mx, syy / n - my * my);
                let cov = sxy / n - mx * my;
                total += ((2.0 * mx * my + c1) * (2.0 * cov + c2))
                    / ((mx * mx + my * my + c1) * (vx + vy + c2));
                count += 1;
            }
        }
        total / count as f64
    }
}

fn luma(bytes: &[u8]) -> (Vec<f32>, usize, usize) {
    let img = image::load_from_memory(bytes).unwrap().into_rgb8();
    let (w, h) = (img.width() as usize, img.height() as usize);
    let raw = img.as_raw();
    let mut y = Vec::with_capacity(w * h);
    for p in raw.as_chunks::<3>().0 {
        y.push(0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2]));
    }
    (y, w, h)
}

/// The smallest output of `format` from the proxy whose SSIM against the
/// source is at least 0.95: the lowest such quality, by bisection, and its
/// size.
async fn at_ssim(h: &Harness, name: &str, format: &str, reference: &Reference) -> (u8, usize) {
    let fetch = async |q: u8| {
        let got = h
            .get(&format!("/{name}?format={format}&quality={q}"), &[])
            .await;
        assert_eq!(got.header("content-type"), format!("image/{format}"));
        (reference.ssim(&got.body), got.body.len())
    };
    let (mut lo, mut hi) = (1u8, 100u8);
    assert!(fetch(100).await.0 >= 0.95, "{name} {format} at 100");
    while lo < hi {
        let mid = (lo + hi) / 2;
        if fetch(mid).await.0 >= 0.95 {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    let (score, len) = fetch(lo).await;
    assert!(score >= 0.95);
    (lo, len)
}

#[tokio::test]
async fn webp_at_ssim_0_95_is_at_least_25_percent_smaller_than_the_source_jpeg() {
    let origin = origin().await;
    let h = node(&origin, settings());
    let (mut sources, mut webps, mut jpegs) = (0, 0, 0);
    for name in PHOTOS {
        let source = fixture(name);
        let reference = Reference::new(&source);
        let (wq, webp) = at_ssim(&h, name, "webp", &reference).await;
        let (jq, jpeg) = at_ssim(&h, name, "jpeg", &reference).await;
        println!(
            "{name}: source {} B; WebP {webp} B at q{wq}; JPEG {jpeg} B at q{jq} \
             (SSIM 0.95); WebP {:.1}% under the source, {:.1}% under the JPEG",
            source.len(),
            100.0 * (1.0 - webp as f64 / source.len() as f64),
            100.0 * (1.0 - webp as f64 / jpeg as f64),
        );
        // Every image on its own, as well as the set, against the source
        // and against a JPEG made to the same SSIM.
        assert!(webp * 4 <= source.len() * 3, "{name}");
        assert!(webp * 4 <= jpeg * 3, "{name}");
        sources += source.len();
        webps += webp;
        jpegs += jpeg;
    }
    println!(
        "fixture set: WebP {webps} B, {:.1}% under the source JPEGs ({sources} B) \
         and {:.1}% under JPEGs at the same SSIM ({jpegs} B)",
        100.0 * (1.0 - webps as f64 / sources as f64),
        100.0 * (1.0 - webps as f64 / jpegs as f64),
    );
    assert!(webps * 4 <= sources * 3);
    assert!(webps * 4 <= jpegs * 3);
    // Every source was fetched once, however many variants it gave.
    assert_eq!(origin.hits(), PHOTOS.len());
}

#[tokio::test]
async fn a_transform_over_its_cpu_budget_is_refused_and_the_original_served() {
    let origin = origin().await;
    let h = node(
        &origin,
        ImageSettings {
            budget: Budget {
                cpu: Duration::from_micros(1),
                ..Budget::default()
            },
            ..ImageSettings::default()
        },
    );
    for round in 0..2 {
        let got = h
            .get("/city.jpg?width=800&format=webp", &[("accept", BROWSER)])
            .await;
        assert_eq!(got.status, StatusCode::OK);
        assert_eq!(got.body, fixture("city.jpg"));
        assert_eq!(got.header("content-type"), "image/jpeg");
        let status = got.cache_status();
        assert!(status.ends_with("; detail=image-refused-cpu"), "{status}");
        if round == 1 {
            assert!(status.starts_with("test-node; hit"), "{status}");
        }
        assert_eq!(refusals(&h, "cpu"), round + 1);
    }
    assert_eq!(transforms(&h), 0);
    assert_eq!(origin.hits(), 1);
}

#[tokio::test]
async fn a_source_over_50_megapixels_is_refused_and_the_original_served() {
    let origin = origin().await;
    // The default budget: 50 megapixels.
    let h = node(&origin, settings());
    let got = h.get("/huge.png?width=800", &[("accept", BROWSER)]).await;
    assert_eq!(got.status, StatusCode::OK);
    assert_eq!(got.body, huge_png());
    assert_eq!(got.header("content-type"), "image/png");
    assert!(
        got.cache_status().ends_with("detail=image-refused-pixels"),
        "{}",
        got.cache_status()
    );
    assert_eq!(refusals(&h, "pixels"), 1);

    // A lower budget refuses a real photo the same way.
    let small = node(
        &origin,
        ImageSettings {
            budget: Budget {
                max_source_pixels: 1_000_000,
                ..settings().budget
            },
            ..settings()
        },
    );
    let got = small.get("/landscape.jpg?width=100", &[]).await;
    assert_eq!(got.body, fixture("landscape.jpg"));
    assert_eq!(refusals(&small, "pixels"), 1);
}

#[tokio::test]
async fn purging_the_source_purges_every_variant() {
    let origin = origin().await;
    let h = node(&origin, settings());
    let targets = [
        "/macro.jpg?width=100&format=jpeg",
        "/macro.jpg?width=200&format=webp",
        "/macro.jpg?height=90&fit=scale-down&format=webp",
    ];
    for t in targets {
        assert!(h.get(t, &[]).await.cache_status().contains("stored"), "{t}");
        assert!(h.get(t, &[]).await.cache_status().contains("hit"), "{t}");
    }
    let other = "/landscape.jpg?width=100&format=jpeg";
    h.get(other, &[]).await;
    assert_eq!((transforms(&h), origin.hits()), (4, 2));

    // By URL: the source counts, its variants go with it.
    let key: Arc<str> = "example.com/macro.jpg".into();
    assert_eq!(h.proxy.cache.purge(&[PurgeTarget::Key(key)]).await, 1);
    for t in targets {
        let got = h.get(t, &[]).await;
        assert!(got.cache_status().contains("fwd=miss"), "{t}");
    }
    assert_eq!((transforms(&h), origin.hits()), (7, 3));
    assert!(h.get(other, &[]).await.cache_status().contains("hit"));

    // By the source's surrogate key, which its variants carry.
    h.proxy
        .cache
        .purge(&[PurgeTarget::Tag("product".into())])
        .await;
    for t in targets.iter().chain([&other]) {
        assert!(
            h.get(t, &[]).await.cache_status().contains("fwd=miss"),
            "{t}"
        );
    }
    assert_eq!((transforms(&h), origin.hits()), (11, 5));
}

#[tokio::test]
async fn a_variant_answers_conditionals_and_head() {
    let origin = origin().await;
    let h = node(&origin, settings());
    let target = "/logo.png?width=320";
    let first = h.get(target, &[("accept", "image/webp")]).await;
    assert_eq!(first.header("content-type"), "image/webp");
    // The PNG's transparency survives: a corner is clear, the middle not.
    let img = image::load_from_memory(&first.body).unwrap().into_rgba8();
    assert_eq!(img.dimensions(), (320, 160));
    assert_eq!(img.get_pixel(0, 0)[3], 0);
    assert_eq!(img.get_pixel(80, 80)[3], 255);

    let etag = first.header("etag").to_owned();
    let not_modified = h
        .get(
            target,
            &[("accept", "image/webp"), ("if-none-match", &etag)],
        )
        .await;
    assert_eq!(not_modified.status, StatusCode::NOT_MODIFIED);
    assert!(not_modified.body.is_empty());
    assert_eq!(vary(&not_modified), ["accept"]);
    let ranged = h
        .get(target, &[("accept", "image/webp"), ("range", "bytes=0-9")])
        .await;
    assert_eq!(ranged.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(ranged.body, first.body.slice(0..10));

    let head = h
        .send("HEAD", target, &[("accept", "image/webp")], "")
        .await;
    assert_eq!(head.status, StatusCode::OK);
    assert_eq!(head.header("content-type"), "image/webp");
    assert!(head.cache_status().contains("hit"));
    assert!(head.body.is_empty());
    // A HEAD for a variant not made yet is answered as the source.
    let head = h
        .send(
            "HEAD",
            "/logo.png?width=100",
            &[("accept", "image/webp")],
            "",
        )
        .await;
    assert_eq!(head.header("content-type"), "image/png");
    assert_eq!(transforms(&h), 1);
}

#[tokio::test]
async fn sources_that_cannot_be_transformed_are_served_as_they_are() {
    let origin = origin().await;
    let h = node(&origin, settings());

    let bad = h.get("/city.jpg?width=abc", &[]).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert!(
        String::from_utf8_lossy(&bad.body).starts_with("invalid image options: "),
        "{:?}",
        bad.body
    );
    assert_eq!(bad.cache_status(), "test-node; detail=image-options");
    assert_eq!(
        origin.hits(),
        0,
        "an invalid request never reaches the origin"
    );

    let text = h.get("/notes.txt?width=100", &[]).await;
    assert_eq!(text.body, "not an image\n");
    assert!(
        text.cache_status()
            .ends_with("detail=image-refused-unsupported")
    );
    assert_eq!(refusals(&h, "unsupported"), 1);

    let missing = h.get("/gone.jpg?width=100", &[("accept", BROWSER)]).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.body, "no such image\n");
    assert_eq!(vary(&missing), ["accept"]);

    // POST is not an image request: its parameters go to the origin.
    let post = h.send("POST", "/notes.txt?width=100", &[], "x").await;
    assert_eq!(post.status, StatusCode::OK);
    assert_eq!(origin.last().uri, "/notes.txt?width=100");
    assert_eq!(transforms(&h), 0);
}

#[tokio::test]
async fn a_source_the_cache_may_not_keep_gives_variants_that_are_not_kept() {
    let origin = origin().await;
    let h = node(&origin, settings());
    for _ in 0..2 {
        let got = h.get("/private.jpg?width=64&format=webp", &[]).await;
        assert_eq!(got.header("content-type"), "image/webp");
        assert_eq!(got.header("cache-control"), "no-store");
        let status = got.cache_status();
        assert!(status.starts_with("test-node; fwd=miss"), "{status}");
        assert!(!status.contains("stored"), "{status}");
    }
    assert_eq!((transforms(&h), origin.hits()), (2, 2));

    // Over the byte limit for a source read from the response.
    let tight = node(
        &origin,
        ImageSettings {
            max_source_bytes: 1000,
            ..settings()
        },
    );
    let got = tight.get("/private.jpg?width=64&format=webp", &[]).await;
    assert_eq!(got.body, fixture("macro.jpg"));
    assert!(got.cache_status().ends_with("detail=image-too-large"));
    assert_eq!(transforms(&tight), 0);
}

#[tokio::test]
async fn a_stale_source_is_transformed_while_it_is_refreshed() {
    let origin = origin().await;
    let h = node(&origin, settings());
    origin.use_clock(&h.clock);
    let first = h.get("/stale.jpg?width=50&format=jpeg", &[]).await;
    assert!(first.cache_status().contains("stored"));
    h.clock.advance(Duration::from_secs(5));
    // The variant is stale too; a client that accepts that gets it.
    let accepted = h
        .get(
            "/stale.jpg?width=50&format=jpeg",
            &[("cache-control", "max-stale=60")],
        )
        .await;
    assert_eq!(accepted.body, first.body);
    assert!(
        accepted.cache_status().ends_with("detail=max-stale"),
        "{}",
        accepted.cache_status()
    );
    // Otherwise it is made again from the stale source, served at once
    // while the source is refreshed in the background.
    let again = h.get("/stale.jpg?width=50&format=jpeg", &[]).await;
    assert_eq!(again.header("content-type"), "image/jpeg");
    assert!(again.cache_status().contains("detail=image-transform"));
    assert_eq!(transforms(&h), 2);
    for _ in 0..100 {
        if origin.hits() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(origin.hits(), 2, "the source was refreshed");
}

async fn get_on(proxy: Arc<cachet::proxy::Proxy>, target: &str) -> (StatusCode, HeaderMap, Bytes) {
    let req = http::Request::builder()
        .uri(target)
        .header("host", "example.com")
        .header("accept", BROWSER)
        .body(Full::new(Bytes::new()))
        .unwrap();
    let resp = proxy.handle(req, "192.0.2.1:5000".parse().unwrap()).await;
    let (parts, body) = resp.into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    (parts.status, parts.headers, body)
}

#[tokio::test]
async fn concurrent_requests_for_one_variant_share_one_transform() {
    let origin = origin().await;
    origin.set_delay(Duration::from_millis(200));
    let h = node(&origin, settings());
    let tasks: Vec<_> = (0..8)
        .map(|_| tokio::spawn(get_on(h.proxy.clone(), "/macro.jpg?width=160")))
        .collect();
    let mut bodies = Vec::new();
    let mut collapsed = 0;
    for t in tasks {
        let (status, headers, body) = t.await.unwrap();
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers["content-type"], "image/avif");
        if headers["cache-status"]
            .to_str()
            .unwrap()
            .contains("collapsed")
        {
            collapsed += 1;
        }
        bodies.push(body);
    }
    assert!(bodies.windows(2).all(|w| w[0] == w[1]));
    assert_eq!(transforms(&h), 1);
    assert_eq!(origin.hits(), 1);
    assert!(collapsed >= 1, "followers waited for the transform");

    // Followers of a refused transform each go on alone, and every one
    // gets the original.
    let refusing = node(
        &origin,
        ImageSettings {
            budget: Budget {
                cpu: Duration::from_micros(1),
                ..Budget::default()
            },
            ..ImageSettings::default()
        },
    );
    let tasks: Vec<_> = (0..4)
        .map(|_| tokio::spawn(get_on(refusing.proxy.clone(), "/city.jpg?width=160")))
        .collect();
    for t in tasks {
        let (_, headers, body) = t.await.unwrap();
        assert_eq!(body, fixture("city.jpg"));
        assert_eq!(headers["content-type"], "image/jpeg");
    }
    assert_eq!(refusals(&refusing, "cpu"), 4);
}

#[tokio::test]
async fn an_unreachable_origin_is_an_error_that_still_varies() {
    let down = closed_port().await;
    let h = harness(&[down], |_, s| s.images = Some(settings()));
    let got = h.get("/a.jpg?width=10", &[]).await;
    assert_eq!(got.status, StatusCode::BAD_GATEWAY);
    assert_eq!(vary(&got), ["accept"]);
    assert!(
        got.cache_status().contains("detail=connect"),
        "{}",
        got.cache_status()
    );
}
