//! Encoding, the last stage of a transform: the pixels the pipeline
//! decoded, resized and oriented, written out as AVIF, WebP or JPEG, and
//! the choice among them for a request that leaves the format to the
//! client's `Accept`.
//!
//! The encoders:
//!
//! - **AVIF** with `ravif` (rav1e with its x86 assembly), 8-bit 4:4:4
//!   YCbCr, on the calling thread. rav1e is by far the most costly of the
//!   three, so it runs at a fast preset ([`EncodeConfig::avif_speed`], 9 by
//!   default of rav1e's 1 to 10): an 800 pixel wide photo takes about
//!   110 ms of one core, inside the transform's 200 ms CPU budget. Transparent pixels are stored in an alpha
//!   plane; an RGBA frame with no transparent pixel is written without one.
//! - **WebP** lossy, with libwebp through the `webp` crate, at method 1
//!   ([`EncodeConfig::webp_method`]) of libwebp's 0 to 6: a 1,024 pixel
//!   photo in about 11 ms, where libwebp's default method 4 takes 50 ms for
//!   a file 13% smaller, which would put the whole transform over its 40 ms
//!   target. Alpha is kept, itself compressed losslessly.
//! - **JPEG** baseline with `image`'s encoder. JPEG has no alpha, so an
//!   RGBA frame is composited over white first.
//!
//! A request's `quality` (1 to 100) is handed to the encoder as is; each
//! scale is its encoder's own, close to JPEG's at the same number. Without
//! one each format has its default ([`Qualities`]), chosen so the three
//! look alike: AVIF 60, WebP 80 and JPEG 85.
//!
//! [`negotiate`] picks the format for `format=auto` from `Accept`. AVIF and
//! WebP are chosen only when the client names them (`image/avif`,
//! `image/webp`); a wildcard does not count, as clients that send `*/*`
//! include ones that decode neither. JPEG is what every client decodes, so
//! it is also matched by `image/*` and `*/*`, and is the answer when the
//! client accepts nothing better. Among the formats the client accepts,
//! the one with the highest `q` wins, and a tie goes to the smaller format:
//! AVIF, then WebP, then JPEG.

use std::fmt;

use bytes::Bytes;
use http::header::{ACCEPT, HeaderMap};
use image::ImageEncoder;
use image::codecs::jpeg::JpegEncoder;

use super::options::{Format, FormatChoice};
use super::pipeline::{Frame, Layout};

/// The quality each format is encoded at when a request does not give one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Qualities {
    pub avif: u8,
    pub webp: u8,
    pub jpeg: u8,
}

impl Default for Qualities {
    /// AVIF 60, WebP 80, JPEG 85.
    fn default() -> Self {
        Qualities {
            avif: 60,
            webp: 80,
            jpeg: 85,
        }
    }
}

impl Qualities {
    /// The default quality for `format`, clamped to 1 to 100.
    pub fn of(&self, format: Format) -> u8 {
        match format {
            Format::Avif => self.avif,
            Format::Webp => self.webp,
            Format::Jpeg => self.jpeg,
        }
        .clamp(1, 100)
    }
}

/// How the encoders are set up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EncodeConfig {
    /// The quality each format is encoded at when a request gives none.
    pub qualities: Qualities,
    /// rav1e's speed preset, 1 (slowest, smallest) to 10 (fastest).
    pub avif_speed: u8,
    /// libwebp's method, 0 (fastest) to 6 (slowest, smallest).
    pub webp_method: u8,
}

impl Default for EncodeConfig {
    /// The default qualities, AVIF at speed 9 and WebP at method 1.
    fn default() -> Self {
        EncodeConfig {
            qualities: Qualities::default(),
            avif_speed: 9,
            webp_method: 1,
        }
    }
}

/// An encoded image.
#[derive(Clone, PartialEq, Eq)]
pub struct Encoded {
    pub format: Format,
    /// The quality it was encoded at, 1 to 100.
    pub quality: u8,
    pub width: u32,
    pub height: u32,
    pub bytes: Bytes,
}

impl fmt::Debug for Encoded {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Encoded")
            .field("format", &self.format)
            .field("quality", &self.quality)
            .field("width", &self.width)
            .field("height", &self.height)
            .field("bytes", &self.bytes.len())
            .finish()
    }
}

impl Encoded {
    /// The value of the response's `Content-Type`.
    pub fn media_type(&self) -> &'static str {
        self.format.media_type()
    }
}

/// An encoder that failed on a frame. It names the format and the
/// encoder's own reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodeError {
    pub format: Format,
    pub reason: String,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the {} encoder failed: {}",
            self.format.as_str(),
            self.reason
        )
    }
}

impl std::error::Error for EncodeError {}

/// `frame` encoded as `format`, at `quality` (clamped to 1 to 100) or the
/// format's default from `config`.
pub fn encode(
    frame: &Frame,
    format: Format,
    quality: Option<u8>,
    config: &EncodeConfig,
) -> Result<Encoded, EncodeError> {
    let quality = quality
        .unwrap_or_else(|| config.qualities.of(format))
        .clamp(1, 100);
    let error = |reason: String| EncodeError { format, reason };
    let bytes = match format {
        Format::Avif => avif(frame, quality, config.avif_speed).map_err(error)?,
        Format::Webp => webp(frame, quality, config.webp_method).map_err(error)?,
        Format::Jpeg => jpeg(frame, quality).map_err(error)?,
    };
    Ok(Encoded {
        format,
        quality,
        width: frame.width(),
        height: frame.height(),
        bytes: Bytes::from(bytes),
    })
}

fn avif(frame: &Frame, quality: u8, speed: u8) -> Result<Vec<u8>, String> {
    let (w, h) = (frame.width() as usize, frame.height() as usize);
    let encoder = ravif::Encoder::new()
        .with_quality(f32::from(quality))
        .with_alpha_quality(f32::from(quality))
        .with_speed(speed.clamp(1, 10))
        .with_bit_depth(ravif::BitDepth::Eight)
        .with_internal_color_model(ravif::ColorModel::YCbCr)
        .with_alpha_color_mode(ravif::AlphaColorMode::UnassociatedClean)
        .with_num_threads(Some(1));
    let encoded = match frame.layout() {
        Layout::Rgb8 => {
            let pixels: Vec<ravif::RGB8> = frame
                .pixels()
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| ravif::RGB8::new(p[0], p[1], p[2]))
                .collect();
            encoder.encode_rgb(ravif::Img::new(&pixels[..], w, h))
        }
        Layout::Rgba8 => {
            let pixels: Vec<ravif::RGBA8> = frame
                .pixels()
                .as_chunks::<4>()
                .0
                .iter()
                .map(|p| ravif::RGBA8::new(p[0], p[1], p[2], p[3]))
                .collect();
            encoder.encode_rgba(ravif::Img::new(&pixels[..], w, h))
        }
    };
    encoded.map(|e| e.avif_file).map_err(|e| e.to_string())
}

fn webp(frame: &Frame, quality: u8, method: u8) -> Result<Vec<u8>, String> {
    let (w, h) = (frame.width(), frame.height());
    let encoder = match frame.layout() {
        Layout::Rgb8 => webp::Encoder::from_rgb(frame.pixels(), w, h),
        Layout::Rgba8 => webp::Encoder::from_rgba(frame.pixels(), w, h),
    };
    let mut config =
        webp::WebPConfig::new().map_err(|()| "libwebp is not the version built".to_string())?;
    config.lossless = 0;
    config.quality = f32::from(quality);
    config.method = i32::from(method.min(6));
    config.alpha_compression = 1;
    config.alpha_quality = 100;
    // On the worker's own thread, like the other stages.
    config.thread_level = 0;
    encoder
        .encode_advanced(&config)
        .map(|memory| memory.to_vec())
        .map_err(|e| format!("{e:?}"))
}

fn jpeg(frame: &Frame, quality: u8) -> Result<Vec<u8>, String> {
    let (w, h) = (frame.width(), frame.height());
    let flat;
    let rgb = match frame.layout() {
        Layout::Rgb8 => frame.pixels(),
        Layout::Rgba8 => {
            flat = over_white(frame.pixels());
            &flat[..]
        }
    };
    // About a tenth of the raw size is a good first guess for a photo.
    let mut out = Vec::with_capacity(rgb.len() / 10 + 1024);
    JpegEncoder::new_with_quality(&mut out, quality)
        .write_image(rgb, w, h, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Straight-alpha RGBA composited over white, as RGB.
fn over_white(rgba: &[u8]) -> Vec<u8> {
    let mut rgb = Vec::with_capacity(rgba.len() / 4 * 3);
    for p in rgba.as_chunks::<4>().0 {
        let a = u32::from(p[3]);
        for &c in &p[..3] {
            // c * a + 255 * (255 - a), over 255, rounded.
            let v = u32::from(c) * a + 255 * (255 - a);
            rgb.push(((v + 127) / 255) as u8);
        }
    }
    rgb
}

/// The format a response is encoded in: the one asked for, or for
/// [`FormatChoice::Auto`] the best the request's `Accept` allows.
pub fn negotiate(choice: FormatChoice, headers: &HeaderMap) -> Format {
    match choice {
        FormatChoice::Fixed(format) => format,
        FormatChoice::Auto => {
            let mut accept = Accepted::default();
            for value in headers.get_all(ACCEPT) {
                if let Ok(value) = value.to_str() {
                    accept.read(value);
                }
            }
            accept.best()
        }
    }
}

/// What an `Accept` header says of each output format: the `q` of the
/// most specific media range that matches it, in thousandths, and how
/// specific that range was.
#[derive(Debug, Default, Clone, Copy)]
struct Accepted {
    /// `(specificity, q)` for AVIF, WebP and JPEG; specificity 0 is no
    /// match, 1 is `*/*`, 2 is `image/*` and 3 the exact type.
    formats: [(u8, u16); 3],
}

impl Accepted {
    fn read(&mut self, value: &str) {
        for range in value.split(',') {
            let mut parts = range.split(';');
            let media = parts.next().unwrap_or("").trim();
            let Some((kind, sub)) = media.split_once('/') else {
                continue;
            };
            let (kind, sub) = (kind.trim(), sub.trim());
            let mut q = Some(1000);
            for param in parts {
                let Some((name, value)) = param.split_once('=') else {
                    continue;
                };
                if name.trim().eq_ignore_ascii_case("q") {
                    q = parse_q(value.trim());
                }
            }
            // A range whose q does not parse is ignored.
            let Some(q) = q else { continue };
            for (slot, format) in self.formats.iter_mut().zip(Format::ALL) {
                let Some(specificity) = specificity(kind, sub, format) else {
                    continue;
                };
                // The most specific range decides; among equally specific
                // ones (the same type listed twice), the highest q.
                if specificity > slot.0 || specificity == slot.0 && q > slot.1 {
                    *slot = (specificity, q);
                }
            }
        }
    }

    fn best(&self) -> Format {
        // Format::ALL is in order of preference, so a strict comparison
        // keeps the first of a tie.
        let mut best = (Format::Jpeg, 0);
        for (&(_, q), format) in self.formats.iter().zip(Format::ALL) {
            if q > best.1 {
                best = (format, q);
            }
        }
        best.0
    }
}

/// How specifically `kind/sub` names `format`, or `None` when it does not
/// match it. AVIF and WebP match only their exact type.
fn specificity(kind: &str, sub: &str, format: Format) -> Option<u8> {
    let (want_kind, want_sub) = format
        .media_type()
        .split_once('/')
        .expect("a media type has a slash");
    if kind.eq_ignore_ascii_case(want_kind) && sub.eq_ignore_ascii_case(want_sub) {
        return Some(3);
    }
    if format != Format::Jpeg {
        return None;
    }
    // image/pjpeg is an old name some clients still send for JPEG.
    if kind.eq_ignore_ascii_case("image") && sub.eq_ignore_ascii_case("pjpeg") {
        return Some(3);
    }
    match (kind, sub) {
        ("*", "*") => Some(1),
        (k, "*") if k.eq_ignore_ascii_case("image") => Some(2),
        _ => None,
    }
}

/// An RFC 9110 qvalue, `0` to `1` with at most three decimals, in
/// thousandths.
fn parse_q(value: &str) -> Option<u16> {
    let (whole, frac) = value.split_once('.').unwrap_or((value, ""));
    if frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let mut thousandths: u16 = 0;
    for (i, b) in frac.bytes().enumerate() {
        thousandths += u16::from(b - b'0') * [100, 10, 1][i];
    }
    match whole {
        "0" => Some(thousandths),
        "1" if thousandths == 0 => Some(1000),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderValue;
    use image::{DynamicImage, GenericImageView};
    use proptest::prelude::*;

    fn accept(value: &str) -> Format {
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_str(value).unwrap());
        negotiate(FormatChoice::Auto, &headers)
    }

    #[test]
    fn negotiates_what_browsers_send() {
        // Chromium, Firefox and Safari image requests.
        assert_eq!(
            accept("image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8"),
            Format::Avif
        );
        assert_eq!(
            accept("image/avif,image/webp,image/png,image/svg+xml,image/*;q=0.8,*/*;q=0.5"),
            Format::Avif
        );
        assert_eq!(
            accept(
                "image/webp,image/avif,image/jxl,image/heic,image/heic-sequence,video/*;q=0.8,image/png,image/svg+xml,image/*;q=0.8,*/*;q=0.5"
            ),
            Format::Avif
        );
        // A browser without AVIF.
        assert_eq!(accept("image/webp,*/*"), Format::Webp);
        // Without Accept, or with only wildcards: JPEG.
        assert_eq!(
            negotiate(FormatChoice::Auto, &HeaderMap::new()),
            Format::Jpeg
        );
        assert_eq!(accept("*/*"), Format::Jpeg);
        assert_eq!(accept("image/*"), Format::Jpeg);
        assert_eq!(accept("text/html"), Format::Jpeg);
    }

    #[test]
    fn negotiates_by_q_then_by_size() {
        assert_eq!(accept("image/avif;q=0.5,image/webp"), Format::Webp);
        assert_eq!(accept("image/webp;q=0.9, image/jpeg"), Format::Jpeg);
        assert_eq!(accept("image/webp;q=0.9, image/*;q=0.95"), Format::Jpeg);
        assert_eq!(accept("image/webp;q=0.9, */*;q=0.9"), Format::Webp);
        assert_eq!(accept("image/avif;q=0,image/webp;q=0.1"), Format::Webp);
        // A refused type is not chosen; JPEG is the last resort.
        assert_eq!(accept("image/avif;q=0,image/webp;q=0"), Format::Jpeg);
        assert_eq!(accept("image/jpeg;q=0,image/avif;q=0"), Format::Jpeg);
        // The most specific range wins over a wildcard, either way.
        assert_eq!(
            accept("image/jpeg;q=0.1,image/*,image/webp;q=0.5"),
            Format::Webp
        );
        assert_eq!(
            accept("image/*;q=0.1,image/jpeg,image/webp;q=0.5"),
            Format::Jpeg
        );
        assert_eq!(accept("image/pjpeg,image/webp;q=0.5"), Format::Jpeg);
    }

    #[test]
    fn negotiation_reads_loosely_written_headers() {
        assert_eq!(accept("IMAGE/AVIF ; Q=1"), Format::Avif);
        assert_eq!(
            accept(" image/webp ;level=1; q=0.7 , image/jpeg;q=0.6"),
            Format::Webp
        );
        // A q that does not parse drops its range.
        assert_eq!(accept("image/avif;q=1.5,image/webp"), Format::Webp);
        assert_eq!(accept("image/avif;q=0.1234,image/webp;q=0.1"), Format::Webp);
        assert_eq!(accept("image/avif;q=,image/webp;q=0.1"), Format::Webp);
        assert_eq!(accept("image/avif;q=x,image/webp;q=0.1"), Format::Webp);
        // Empty and broken ranges, and a parameter without a value.
        assert_eq!(accept(",,image,;q=1,image/avif;foo"), Format::Avif);
        // A type listed twice counts at its highest q.
        assert_eq!(
            accept("image/avif;q=0.1,image/webp;q=0.5,image/avif;q=0.9"),
            Format::Avif
        );
        // Several Accept fields are one list.
        let mut headers = HeaderMap::new();
        headers.append(ACCEPT, HeaderValue::from_static("image/webp;q=0.5"));
        headers.append(ACCEPT, HeaderValue::from_static("image/avif"));
        assert_eq!(negotiate(FormatChoice::Auto, &headers), Format::Avif);
        // A value that is not text is skipped.
        let mut headers = HeaderMap::new();
        headers.append(ACCEPT, HeaderValue::from_bytes(b"image/avif\xff").unwrap());
        headers.append(ACCEPT, HeaderValue::from_static("image/webp"));
        assert_eq!(negotiate(FormatChoice::Auto, &headers), Format::Webp);
    }

    #[test]
    fn a_fixed_format_ignores_accept() {
        let mut headers = HeaderMap::new();
        headers.insert(ACCEPT, HeaderValue::from_static("image/avif"));
        for format in Format::ALL {
            assert_eq!(negotiate(FormatChoice::Fixed(format), &headers), format);
        }
    }

    #[test]
    fn parses_qvalues() {
        assert_eq!(parse_q("1"), Some(1000));
        assert_eq!(parse_q("1."), Some(1000));
        assert_eq!(parse_q("1.000"), Some(1000));
        assert_eq!(parse_q("0"), Some(0));
        assert_eq!(parse_q("0.5"), Some(500));
        assert_eq!(parse_q("0.05"), Some(50));
        assert_eq!(parse_q("0.123"), Some(123));
        assert_eq!(parse_q("1.001"), None);
        assert_eq!(parse_q("2"), None);
        assert_eq!(parse_q(".5"), None);
        assert_eq!(parse_q("0.5x"), None);
        assert_eq!(parse_q("-0"), None);
    }

    proptest! {
        #[test]
        fn negotiation_never_panics(value in "[ -~]{0,200}") {
            if let Ok(value) = HeaderValue::from_str(&value) {
                let mut headers = HeaderMap::new();
                headers.insert(ACCEPT, value);
                negotiate(FormatChoice::Auto, &headers);
            }
        }
    }

    /// A photo-like frame: gradients under a fine texture.
    fn photo(width: u32, height: u32, alpha: bool) -> Frame {
        let image = image::RgbaImage::from_fn(width, height, |x, y| {
            let h = (x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77)).rotate_left(13);
            let noise = (h >> 24) as i32 % 16 - 8;
            let r = (x * 255 / width) as i32 + noise;
            let g = (y * 255 / height) as i32 + noise;
            let b = (((x + y) / 4) % 256) as i32 - noise;
            let a = if alpha { (x * 255 / width) as u8 } else { 255 };
            let [r, g, b] = [r, g, b].map(|c| c.clamp(0, 255) as u8);
            image::Rgba([r, g, b, a])
        });
        if alpha {
            Frame::from_image(DynamicImage::ImageRgba8(image))
        } else {
            Frame::from_image(DynamicImage::ImageRgb8(
                DynamicImage::ImageRgba8(image).into_rgb8(),
            ))
        }
    }

    fn decode(bytes: &[u8], format: image::ImageFormat) -> DynamicImage {
        image::load_from_memory_with_format(bytes, format).unwrap()
    }

    /// The mean absolute difference per channel between two RGB(A)
    /// images of the same size.
    fn mean_error(a: &[u8], b: &[u8]) -> f64 {
        assert_eq!(a.len(), b.len());
        let sum: u64 = a
            .iter()
            .zip(b)
            .map(|(&x, &y)| u64::from(x.abs_diff(y)))
            .sum();
        sum as f64 / a.len() as f64
    }

    #[test]
    fn encodes_webp_that_decodes_to_the_frame() {
        let frame = photo(320, 200, false);
        let out = encode(&frame, Format::Webp, None, &EncodeConfig::default()).unwrap();
        assert_eq!((out.format, out.quality), (Format::Webp, 80));
        assert_eq!((out.width, out.height), (320, 200));
        assert_eq!(out.media_type(), "image/webp");
        assert_eq!(&out.bytes[..4], b"RIFF");
        assert_eq!(&out.bytes[8..16], b"WEBPVP8 ", "lossy, not VP8L");
        let back = decode(&out.bytes, image::ImageFormat::WebP);
        assert_eq!(back.dimensions(), (320, 200));
        assert!(mean_error(back.to_rgb8().as_raw(), frame.pixels()) < 6.0);
        // Far smaller than the pixels.
        assert!(out.bytes.len() < frame.pixels().len() / 4);
    }

    #[test]
    fn encodes_webp_with_alpha() {
        let frame = photo(160, 100, true);
        let out = encode(&frame, Format::Webp, Some(90), &EncodeConfig::default()).unwrap();
        assert_eq!(out.quality, 90);
        let back = decode(&out.bytes, image::ImageFormat::WebP);
        assert!(back.color().has_alpha());
        let back = back.to_rgba8();
        // Alpha is lossless.
        let alpha = |p: &[u8]| {
            p.as_chunks::<4>()
                .0
                .iter()
                .map(|p| p[3])
                .collect::<Vec<_>>()
        };
        assert_eq!(alpha(back.as_raw()), alpha(frame.pixels()));
    }

    #[test]
    fn encodes_jpeg_and_flattens_alpha_over_white() {
        let frame = photo(160, 100, false);
        let out = encode(&frame, Format::Jpeg, None, &EncodeConfig::default()).unwrap();
        assert_eq!((out.quality, &out.bytes[..2]), (85, &[0xff, 0xd8][..]));
        let back = decode(&out.bytes, image::ImageFormat::Jpeg).to_rgb8();
        assert!(mean_error(back.as_raw(), frame.pixels()) < 6.0);

        // Fully transparent on the left, opaque on the right.
        let frame = photo(160, 100, true);
        let out = encode(&frame, Format::Jpeg, Some(95), &EncodeConfig::default()).unwrap();
        let back = decode(&out.bytes, image::ImageFormat::Jpeg).to_rgb8();
        let left = back.get_pixel(1, 50).0;
        assert!(left.iter().all(|&c| c > 240), "{left:?}");
        let right = back.get_pixel(158, 50).0;
        let want = &frame.pixel(158, 50)[..3];
        assert!(
            right.iter().zip(want).all(|(&a, &b)| a.abs_diff(b) < 24),
            "{right:?} {want:?}"
        );
    }

    #[test]
    fn flattens_over_white_exactly() {
        assert_eq!(
            over_white(&[10, 20, 30, 255, 10, 20, 30, 0, 0, 0, 0, 128]),
            vec![10, 20, 30, 255, 255, 255, 127, 127, 127]
        );
    }

    #[test]
    fn encodes_avif() {
        let frame = photo(64, 48, false);
        let out = encode(&frame, Format::Avif, None, &EncodeConfig::default()).unwrap();
        assert_eq!((out.format, out.quality), (Format::Avif, 60));
        assert_eq!(out.media_type(), "image/avif");
        // An ISO BMFF file of brand avif.
        assert_eq!(&out.bytes[4..12], b"ftypavif");
        assert!(out.bytes.len() < frame.pixels().len() / 4);

        // With transparency there is an alpha item; without, there is none.
        let opaque = encode(
            &photo(64, 48, false),
            Format::Avif,
            Some(60),
            &EncodeConfig::default(),
        )
        .unwrap();
        let alpha = encode(
            &photo(64, 48, true),
            Format::Avif,
            Some(60),
            &EncodeConfig::default(),
        )
        .unwrap();
        let has = |bytes: &[u8], what: &[u8]| bytes.windows(what.len()).any(|w| w == what);
        assert!(has(
            &alpha.bytes,
            b"urn:mpeg:mpegB:cicp:systems:auxiliary:alpha"
        ));
        assert!(!has(&opaque.bytes, b"auxiliary:alpha"));
    }

    #[test]
    fn quality_trades_size() {
        let frame = photo(96, 64, false);
        let config = EncodeConfig::default();
        for format in Format::ALL {
            let low = encode(&frame, format, Some(30), &config).unwrap();
            let high = encode(&frame, format, Some(95), &config).unwrap();
            assert!(
                low.bytes.len() < high.bytes.len(),
                "{format:?}: {} >= {}",
                low.bytes.len(),
                high.bytes.len()
            );
        }
        // Out of range qualities are clamped rather than refused.
        let config = EncodeConfig {
            qualities: Qualities {
                avif: 0,
                webp: 200,
                jpeg: 0,
            },
            avif_speed: 0,
            webp_method: 9,
        };
        assert_eq!(config.qualities.of(Format::Webp), 100);
        // AVIF at speed 1 is slow, so on a smaller frame.
        let frame = photo(32, 32, false);
        for format in Format::ALL {
            let out = encode(&frame, format, None, &config).unwrap();
            assert!((1..=100).contains(&out.quality));
            let zero = encode(&frame, format, Some(0), &config).unwrap();
            assert_eq!(zero.quality, 1);
        }
    }

    #[test]
    fn webp_is_smaller_than_jpeg_and_avif_smaller_than_webp() {
        // At the defaults, on a photo-like frame.
        let frame = photo(192, 128, false);
        let config = EncodeConfig::default();
        let size = |f| encode(&frame, f, None, &config).unwrap().bytes.len();
        let (avif, webp, jpeg) = (size(Format::Avif), size(Format::Webp), size(Format::Jpeg));
        assert!(webp < jpeg, "webp {webp}, jpeg {jpeg}");
        assert!(avif < webp, "avif {avif}, webp {webp}");
    }

    #[test]
    fn encoder_errors_name_the_format() {
        let e = EncodeError {
            format: Format::Avif,
            reason: "too small".into(),
        };
        assert_eq!(e.to_string(), "the avif encoder failed: too small");
        let out = encode(
            &photo(8, 8, false),
            Format::Jpeg,
            None,
            &EncodeConfig::default(),
        )
        .unwrap();
        let debug = format!("{out:?}");
        assert!(
            debug.contains("bytes: ") && !debug.contains("255"),
            "{debug}"
        );
    }
}
