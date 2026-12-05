//! What a request asks of an image: its size, fit, quality and format, read
//! from query parameters and client hint headers and validated against the
//! node's limits.
//!
//! The query parameters, each given at most once:
//!
//! | parameter | values | meaning |
//! |-----------|--------|---------|
//! | `width`   | 1 to `max_dimension`, or `auto` | width in CSS pixels; `auto` takes the `Sec-CH-Width` or `Width` hint |
//! | `height`  | 1 to `max_dimension` | height in CSS pixels |
//! | `dpr`     | 1 to 4 (two decimals), or `auto` | device pixel ratio the width and height are multiplied by; `auto` takes `Sec-CH-DPR` or `DPR` |
//! | `fit`     | `scale-down` (default), `contain`, `cover`, `fill` | how the image fills the box |
//! | `quality` | 1 to 100 | encoder quality; absent means the encoder's default |
//! | `format`  | `auto` (default), `avif`, `webp`, `jpeg` (or `jpg`) | output format; `auto` is negotiated from `Accept` |
//!
//! The fits: `scale-down` fits the image inside the box and never enlarges
//! it, `contain` fits it inside the box and may enlarge it, `cover` fills
//! the box and crops what overflows, and `fill` stretches it to the box.
//! `cover` and `fill` need both a width and a height in the query. When
//! `width=auto` finds no hint, the request has no width, and a `cover` or
//! `fill` that lacks a dimension falls back to `scale-down`: a client
//! without client hints gets the image at its own size rather than an
//! error.
//!
//! Parameter names are matched exactly; values are percent-decoded and
//! keywords matched in any case. Any other parameter is left for the
//! origin: [`origin_query`] removes these six from a query, which is what
//! the source object is fetched and cached under. A query with none of the
//! six is not an image request, and [`ImageOptions::parse`] returns `None`.
//!
//! The width and height an [`ImageOptions`] holds are in device pixels,
//! after the pixel ratio, and always within the [`Limits`]: an explicit
//! dimension over `max_dimension`, or an explicit box over
//! `max_output_pixels`, is refused, while a box the pixel ratio or a hint
//! pushes over them is scaled down to fit, keeping its aspect ratio. A
//! client hint that does not parse is ignored rather than refused, as the
//! client did not ask for it in the URL.
//!
//! [`ImageOptions::to_query`] writes the options back in one canonical
//! order with the hints resolved, so two requests that ask for the same
//! output have the same query, which variant keys are built from.

use std::fmt;

use http::header::{ACCEPT, HeaderMap, HeaderName};

/// The bounds every request is held to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The largest width or height, in pixels, before and after the pixel
    /// ratio. At least 1.
    pub max_dimension: u32,
    /// The most pixels in an output box. At least 1.
    pub max_output_pixels: u64,
}

impl Default for Limits {
    /// 8,192 pixels a side and 50 megapixels, the same ceiling the
    /// pipeline puts on a source image.
    fn default() -> Self {
        Limits {
            max_dimension: 8192,
            max_output_pixels: 50_000_000,
        }
    }
}

/// How the image fills the requested box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Fit {
    /// Fit inside the box, never larger than the source.
    #[default]
    ScaleDown,
    /// Fit inside the box, enlarging the source if it is smaller.
    Contain,
    /// Fill the box, cropping what overflows around the centre.
    Cover,
    /// Stretch to the box, ignoring the aspect ratio.
    Fill,
}

impl Fit {
    pub const ALL: [Fit; 4] = [Fit::ScaleDown, Fit::Contain, Fit::Cover, Fit::Fill];

    pub fn as_str(self) -> &'static str {
        match self {
            Fit::ScaleDown => "scale-down",
            Fit::Contain => "contain",
            Fit::Cover => "cover",
            Fit::Fill => "fill",
        }
    }

    /// Whether the fit needs both a width and a height.
    pub fn needs_box(self) -> bool {
        matches!(self, Fit::Cover | Fit::Fill)
    }

    fn parse(value: &str) -> Option<Fit> {
        Fit::ALL
            .into_iter()
            .find(|f| f.as_str().eq_ignore_ascii_case(value))
    }
}

/// An output format the pipeline encodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Format {
    Avif,
    Webp,
    Jpeg,
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Avif, Format::Webp, Format::Jpeg];

    /// The token in the `format` parameter.
    pub fn as_str(self) -> &'static str {
        match self {
            Format::Avif => "avif",
            Format::Webp => "webp",
            Format::Jpeg => "jpeg",
        }
    }

    /// The media type of the encoded image.
    pub fn media_type(self) -> &'static str {
        match self {
            Format::Avif => "image/avif",
            Format::Webp => "image/webp",
            Format::Jpeg => "image/jpeg",
        }
    }
}

/// The output format a request asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FormatChoice {
    /// The best format the client's `Accept` allows.
    #[default]
    Auto,
    /// This format whatever the client accepts.
    Fixed(Format),
}

impl FormatChoice {
    pub fn as_str(self) -> &'static str {
        match self {
            FormatChoice::Auto => "auto",
            FormatChoice::Fixed(f) => f.as_str(),
        }
    }

    fn parse(value: &str) -> Option<FormatChoice> {
        if value.eq_ignore_ascii_case("auto") {
            return Some(FormatChoice::Auto);
        }
        if value.eq_ignore_ascii_case("jpg") {
            return Some(FormatChoice::Fixed(Format::Jpeg));
        }
        Format::ALL
            .into_iter()
            .find(|f| f.as_str().eq_ignore_ascii_case(value))
            .map(FormatChoice::Fixed)
    }
}

/// One of the query parameters an image request may carry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Param {
    Width,
    Height,
    Dpr,
    Fit,
    Quality,
    Format,
}

impl Param {
    pub const ALL: [Param; 6] = [
        Param::Width,
        Param::Height,
        Param::Dpr,
        Param::Fit,
        Param::Quality,
        Param::Format,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Param::Width => "width",
            Param::Height => "height",
            Param::Dpr => "dpr",
            Param::Fit => "fit",
            Param::Quality => "quality",
            Param::Format => "format",
        }
    }

    fn from_name(name: &str) -> Option<Param> {
        Param::ALL.into_iter().find(|p| p.name() == name)
    }
}

/// Why a request's image options were refused. Each is the client's
/// mistake, answered with 400.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OptionError {
    /// The parameter was given more than once.
    Duplicate(Param),
    /// The parameter was given with no value.
    Empty(Param),
    /// The value is not one the parameter takes. The value is cut to 64
    /// bytes.
    Invalid { param: Param, value: String },
    /// The value is a number outside the parameter's range.
    OutOfRange {
        param: Param,
        value: String,
        min: String,
        max: String,
    },
    /// The width and height together are more pixels than the limit.
    TooManyPixels { width: u32, height: u32, max: u64 },
    /// `cover` or `fill` without both a width and a height.
    NeedsBox(Fit),
}

impl fmt::Display for OptionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OptionError::Duplicate(p) => write!(f, "{} is given more than once", p.name()),
            OptionError::Empty(p) => write!(f, "{} has no value", p.name()),
            OptionError::Invalid { param, value } => {
                let expected = match param {
                    Param::Width => "a whole number of pixels or auto",
                    Param::Height => "a whole number of pixels",
                    Param::Dpr => "a number with at most two decimals, or auto",
                    Param::Fit => "scale-down, contain, cover or fill",
                    Param::Quality => "a whole number",
                    Param::Format => "auto, avif, webp, jpeg or jpg",
                };
                write!(f, "{} {value:?} is not {expected}", param.name())
            }
            OptionError::OutOfRange {
                param,
                value,
                min,
                max,
            } => {
                write!(f, "{} {value} is outside {min} to {max}", param.name())
            }
            OptionError::TooManyPixels { width, height, max } => {
                write!(
                    f,
                    "width {width} by height {height} is more than {max} pixels"
                )
            }
            OptionError::NeedsBox(fit) => {
                write!(f, "fit {} needs both a width and a height", fit.as_str())
            }
        }
    }
}

impl std::error::Error for OptionError {}

/// The pixel ratio, in hundredths: 100 is 1x.
const DPR_MIN: u32 = 100;
const DPR_MAX: u32 = 400;

/// The client hint headers, newest name first.
const WIDTH_HINTS: [&str; 2] = ["sec-ch-width", "width"];
const DPR_HINTS: [&str; 2] = ["sec-ch-dpr", "dpr"];

/// What a request asks of an image, validated and resolved to device
/// pixels.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ImageOptions {
    width: Option<u32>,
    height: Option<u32>,
    fit: Fit,
    quality: Option<u8>,
    format: FormatChoice,
    width_hint: bool,
    dpr_hint: bool,
}

/// A dimension or pixel ratio as the query gives it.
#[derive(Clone, Copy)]
enum Given {
    Value(u32),
    Auto,
}

impl ImageOptions {
    /// Reads the image options of a request from its query (without the
    /// leading `?`) and headers. `None` when the query has none of the
    /// image parameters.
    pub fn parse(
        query: &str,
        headers: &HeaderMap,
        limits: &Limits,
    ) -> Result<Option<ImageOptions>, OptionError> {
        let max_dimension = limits.max_dimension.max(1);
        let max_pixels = limits.max_output_pixels.max(1);
        let mut raw: [Option<String>; 6] = Default::default();
        for pair in query.split('&') {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            let Some(param) = Param::from_name(name) else {
                continue;
            };
            let slot = &mut raw[param as usize];
            if slot.is_some() {
                return Err(OptionError::Duplicate(param));
            }
            let value = percent_decode(value).ok_or_else(|| invalid(param, value))?;
            if value.is_empty() {
                return Err(OptionError::Empty(param));
            }
            *slot = Some(value);
        }
        if raw.iter().all(Option::is_none) {
            return Ok(None);
        }
        let get = |p: Param| raw[p as usize].as_deref();

        let dimension = |param: Param, value: &str| -> Result<u32, OptionError> {
            let n = parse_whole(value).ok_or_else(|| invalid(param, value))?;
            if n == 0 || n > u64::from(max_dimension) {
                return Err(out_of_range(param, value, "1", &max_dimension.to_string()));
            }
            Ok(n as u32)
        };
        let width = match get(Param::Width) {
            None => None,
            Some(v) if v.eq_ignore_ascii_case("auto") => Some(Given::Auto),
            Some(v) => Some(Given::Value(dimension(Param::Width, v)?)),
        };
        let height = get(Param::Height)
            .map(|v| dimension(Param::Height, v))
            .transpose()?;
        let dpr = match get(Param::Dpr) {
            None => Given::Value(DPR_MIN),
            Some(v) if v.eq_ignore_ascii_case("auto") => Given::Auto,
            Some(v) => {
                let d = parse_hundredths(v).ok_or_else(|| invalid(Param::Dpr, v))?;
                if !(DPR_MIN..=DPR_MAX).contains(&d) {
                    return Err(out_of_range(Param::Dpr, v, "1", "4"));
                }
                Given::Value(d)
            }
        };
        let fit = match get(Param::Fit) {
            None => Fit::default(),
            Some(v) => Fit::parse(v).ok_or_else(|| invalid(Param::Fit, v))?,
        };
        let quality = match get(Param::Quality) {
            None => None,
            Some(v) => {
                let q = parse_whole(v).ok_or_else(|| invalid(Param::Quality, v))?;
                if !(1..=100).contains(&q) {
                    return Err(out_of_range(Param::Quality, v, "1", "100"));
                }
                Some(q as u8)
            }
        };
        let format = match get(Param::Format) {
            None => FormatChoice::default(),
            Some(v) => FormatChoice::parse(v).ok_or_else(|| invalid(Param::Format, v))?,
        };
        if fit.needs_box() && (width.is_none() || height.is_none()) {
            return Err(OptionError::NeedsBox(fit));
        }
        if let (Some(Given::Value(w)), Some(h)) = (width, height)
            && u64::from(w) * u64::from(h) > max_pixels
        {
            return Err(OptionError::TooManyPixels {
                width: w,
                height: h,
                max: max_pixels,
            });
        }

        // Resolve the hints. A width hint is already in device pixels, so
        // the pixel ratio applies to it only through the height.
        let ratio = match dpr {
            Given::Value(d) => d,
            Given::Auto => dpr_hint(headers).unwrap_or(DPR_MIN),
        };
        // Rounded up, so a fractional device pixel is never lost.
        let scale = |css: u32| -> u64 { (u64::from(css) * u64::from(ratio)).div_ceil(100).max(1) };
        let mut w = match width {
            None => None,
            Some(Given::Value(css)) => Some(scale(css)),
            Some(Given::Auto) => width_hint(headers),
        };
        let mut h = height.map(scale);
        clamp_box(&mut w, &mut h, u64::from(max_dimension), max_pixels);

        let fit = if fit.needs_box() && (w.is_none() || h.is_none()) {
            Fit::ScaleDown
        } else {
            fit
        };
        Ok(Some(ImageOptions {
            width: w.map(|v| v as u32),
            height: h.map(|v| v as u32),
            fit,
            quality,
            format,
            width_hint: matches!(width, Some(Given::Auto)),
            dpr_hint: matches!(dpr, Given::Auto),
        }))
    }

    /// The output width in device pixels, if one was asked for.
    pub fn width(&self) -> Option<u32> {
        self.width
    }

    /// The output height in device pixels, if one was asked for.
    pub fn height(&self) -> Option<u32> {
        self.height
    }

    pub fn fit(&self) -> Fit {
        self.fit
    }

    /// The encoder quality from 1 to 100, if one was asked for.
    pub fn quality(&self) -> Option<u8> {
        self.quality
    }

    pub fn format(&self) -> FormatChoice {
        self.format
    }

    /// The request headers the options were read from, which a response
    /// built from them varies on: `Accept` for `format=auto` and the client
    /// hints for `width=auto` and `dpr=auto`.
    pub fn vary(&self) -> Vec<HeaderName> {
        let mut names = Vec::new();
        if self.format == FormatChoice::Auto {
            names.push(ACCEPT);
        }
        if self.width_hint {
            names.extend(WIDTH_HINTS.map(HeaderName::from_static));
        }
        if self.dpr_hint {
            names.extend(DPR_HINTS.map(HeaderName::from_static));
        }
        names
    }

    /// The options as a query in canonical order, with sizes in device
    /// pixels and the hints resolved: parsing it again without headers
    /// gives the same output. The default fit is left out; the format is
    /// always written, so the query is never empty.
    pub fn to_query(&self) -> String {
        let mut parts = Vec::with_capacity(5);
        if let Some(w) = self.width {
            parts.push(format!("width={w}"));
        }
        if let Some(h) = self.height {
            parts.push(format!("height={h}"));
        }
        if self.fit != Fit::default() {
            parts.push(format!("fit={}", self.fit.as_str()));
        }
        if let Some(q) = self.quality {
            parts.push(format!("quality={q}"));
        }
        parts.push(format!("format={}", self.format.as_str()));
        parts.join("&")
    }
}

/// The query without the image parameters: what the source image is
/// fetched and cached under. Every other pair keeps its order and spelling.
pub fn origin_query(query: &str) -> String {
    query
        .split('&')
        .filter(|pair| {
            let name = pair.split_once('=').map_or(*pair, |(n, _)| n);
            !pair.is_empty() && Param::from_name(name).is_none()
        })
        .collect::<Vec<_>>()
        .join("&")
}

fn invalid(param: Param, value: &str) -> OptionError {
    OptionError::Invalid {
        param,
        value: truncate(value),
    }
}

fn out_of_range(param: Param, value: &str, min: &str, max: &str) -> OptionError {
    OptionError::OutOfRange {
        param,
        value: truncate(value),
        min: min.to_owned(),
        max: max.to_owned(),
    }
}

fn truncate(value: &str) -> String {
    let mut end = value.len().min(64);
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_owned()
}

/// Decodes `%XX` escapes; `None` for a malformed escape or a result that is
/// not UTF-8.
fn percent_decode(value: &str) -> Option<String> {
    if !value.contains('%') {
        return Some(value.to_owned());
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = bytes.get(i + 1..i + 3)?;
            let hex = std::str::from_utf8(hex).ok()?;
            if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// A whole number of at most nine digits.
fn parse_whole(value: &str) -> Option<u64> {
    if value.is_empty() || value.len() > 9 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    value.parse().ok()
}

/// A decimal with at most two decimals, in hundredths.
fn parse_hundredths(value: &str) -> Option<u32> {
    let (whole, frac) = value.split_once('.').unwrap_or((value, ""));
    if value.ends_with('.') || frac.len() > 2 || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let whole = parse_whole(whole)?;
    let frac = format!("{frac:0<2}").parse::<u64>().ok()?;
    u32::try_from(whole * 100 + frac).ok()
}

/// The values of the client hint headers `names`, in that order, trimmed.
fn hint<'a>(headers: &'a HeaderMap, names: &[&str]) -> Vec<&'a str> {
    names
        .iter()
        .filter_map(|n| headers.get(*n))
        .filter_map(|v| v.to_str().ok())
        .map(str::trim)
        .collect()
}

/// `Sec-CH-Width` or `Width`: an integer number of device pixels. 0 is
/// ignored.
fn width_hint(headers: &HeaderMap) -> Option<u64> {
    hint(headers, &WIDTH_HINTS)
        .into_iter()
        .find_map(|v| parse_whole(v).filter(|&n| n > 0))
}

/// `Sec-CH-DPR` or `DPR`: a decimal, rounded to hundredths and held to 1
/// to 4. Structured field decimals have at most three decimals.
fn dpr_hint(headers: &HeaderMap) -> Option<u32> {
    hint(headers, &DPR_HINTS).into_iter().find_map(|v| {
        let (whole, frac) = v.split_once('.').unwrap_or((v, ""));
        if v.ends_with('.') || frac.len() > 3 || !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let whole = parse_whole(whole)?;
        let thousandths = whole * 1000 + format!("{frac:0<3}").parse::<u64>().ok()?;
        if thousandths == 0 {
            return None;
        }
        let hundredths = (thousandths + 5) / 10;
        Some(hundredths.clamp(u64::from(DPR_MIN), u64::from(DPR_MAX)) as u32)
    })
}

/// Scales a box down, keeping its aspect ratio, until each side is at most
/// `max_dimension` and it has at most `max_pixels`. A side never goes below
/// 1.
fn clamp_box(w: &mut Option<u64>, h: &mut Option<u64>, max_dimension: u64, max_pixels: u64) {
    let fits = |w: Option<u64>, h: Option<u64>| {
        w.is_none_or(|w| w <= max_dimension)
            && h.is_none_or(|h| h <= max_dimension)
            && match (w, h) {
                (Some(w), Some(h)) => w * h <= max_pixels,
                _ => true,
            }
    };
    if fits(*w, *h) {
        return;
    }
    let side = w.unwrap_or(0).max(h.unwrap_or(0)) as f64;
    let mut factor = max_dimension as f64 / side;
    if let (Some(a), Some(b)) = (*w, *h) {
        factor = factor.min((max_pixels as f64 / (a as f64 * b as f64)).sqrt());
    }
    let shrink = |v: u64| ((v as f64 * factor.min(1.0)).floor() as u64).clamp(1, max_dimension);
    let (mut nw, mut nh) = (w.map(shrink), h.map(shrink));
    // A side held at one pixel, or float rounding, can leave the box over
    // the pixel limit: then the longer side gives way.
    if let (Some(a), Some(b)) = (nw, nh)
        && a * b > max_pixels
    {
        if a >= b {
            nw = Some((max_pixels / b).max(1));
        } else {
            nh = Some((max_pixels / a).max(1));
        }
    }
    *w = nw;
    *h = nh;
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderValue;
    use proptest::prelude::*;

    fn parse(query: &str) -> Result<Option<ImageOptions>, OptionError> {
        ImageOptions::parse(query, &HeaderMap::new(), &Limits::default())
    }

    fn opts(query: &str) -> ImageOptions {
        parse(query).unwrap().unwrap()
    }

    fn with(headers: &[(&'static str, &str)], query: &str) -> ImageOptions {
        let mut map = HeaderMap::new();
        for (n, v) in headers {
            map.append(*n, HeaderValue::from_str(v).unwrap());
        }
        ImageOptions::parse(query, &map, &Limits::default())
            .unwrap()
            .unwrap()
    }

    #[test]
    fn a_query_without_image_parameters_is_not_an_image_request() {
        assert_eq!(parse(""), Ok(None));
        assert_eq!(parse("v=3&w=800&Width=10&widths=2"), Ok(None));
    }

    #[test]
    fn reads_every_parameter() {
        let o = opts("v=3&width=800&height=600&fit=cover&quality=70&format=webp");
        assert_eq!(o.width(), Some(800));
        assert_eq!(o.height(), Some(600));
        assert_eq!(o.fit(), Fit::Cover);
        assert_eq!(o.quality(), Some(70));
        assert_eq!(o.format(), FormatChoice::Fixed(Format::Webp));
        assert_eq!(
            o.to_query(),
            "width=800&height=600&fit=cover&quality=70&format=webp"
        );
    }

    #[test]
    fn defaults_are_scale_down_and_auto() {
        let o = opts("width=800");
        assert_eq!(o.fit(), Fit::ScaleDown);
        assert_eq!(o.format(), FormatChoice::Auto);
        assert_eq!(o.quality(), None);
        assert_eq!(o.height(), None);
        assert_eq!(o.vary(), vec![ACCEPT]);
        assert_eq!(o.to_query(), "width=800&format=auto");
        assert_eq!(opts("format=auto").to_query(), "format=auto");
    }

    #[test]
    fn keywords_match_in_any_case_and_values_are_percent_decoded() {
        let o = opts("fit=Scale%2Ddown&format=JPG&width=%38%30");
        assert_eq!(o.fit(), Fit::ScaleDown);
        assert_eq!(o.format(), FormatChoice::Fixed(Format::Jpeg));
        assert_eq!(o.width(), Some(80));
        assert!(o.vary().is_empty());
        for f in Fit::ALL {
            assert_eq!(Fit::parse(f.as_str()), Some(f));
        }
        for f in Format::ALL {
            assert_eq!(
                FormatChoice::parse(f.as_str()),
                Some(FormatChoice::Fixed(f))
            );
            assert!(f.media_type().ends_with(f.as_str()));
        }
    }

    #[test]
    fn refuses_mistakes_naming_the_parameter() {
        let cases: &[(&str, OptionError)] = &[
            ("width=1&width=2", OptionError::Duplicate(Param::Width)),
            ("quality=", OptionError::Empty(Param::Quality)),
            ("fit", OptionError::Empty(Param::Fit)),
            ("width=abc", invalid(Param::Width, "abc")),
            ("width=-1", invalid(Param::Width, "-1")),
            ("width=1.5", invalid(Param::Width, "1.5")),
            ("height=auto", invalid(Param::Height, "auto")),
            ("width=0", out_of_range(Param::Width, "0", "1", "8192")),
            (
                "height=8193",
                out_of_range(Param::Height, "8193", "1", "8192"),
            ),
            ("width=9999999999", invalid(Param::Width, "9999999999")),
            ("quality=0", out_of_range(Param::Quality, "0", "1", "100")),
            (
                "quality=101",
                out_of_range(Param::Quality, "101", "1", "100"),
            ),
            ("quality=high", invalid(Param::Quality, "high")),
            ("dpr=0.5", out_of_range(Param::Dpr, "0.5", "1", "4")),
            ("dpr=4.01", out_of_range(Param::Dpr, "4.01", "1", "4")),
            ("dpr=1.125", invalid(Param::Dpr, "1.125")),
            ("dpr=2.", invalid(Param::Dpr, "2.")),
            ("dpr=.5", invalid(Param::Dpr, ".5")),
            ("fit=stretch", invalid(Param::Fit, "stretch")),
            ("format=gif", invalid(Param::Format, "gif")),
            ("format=%zz", invalid(Param::Format, "%zz")),
            ("format=%f", invalid(Param::Format, "%f")),
            ("format=%ff", invalid(Param::Format, "%ff")),
            ("fit=cover&width=10", OptionError::NeedsBox(Fit::Cover)),
            ("fit=fill&height=10", OptionError::NeedsBox(Fit::Fill)),
            (
                "width=8000&height=8000",
                OptionError::TooManyPixels {
                    width: 8000,
                    height: 8000,
                    max: 50_000_000,
                },
            ),
        ];
        for (query, want) in cases {
            assert_eq!(parse(query).as_ref(), Err(want), "{query}");
        }
    }

    #[test]
    fn errors_read_as_sentences() {
        let messages = [
            (parse("width=1&width=1"), "width is given more than once"),
            (parse("dpr="), "dpr has no value"),
            (
                parse("width=x"),
                "width \"x\" is not a whole number of pixels or auto",
            ),
            (
                parse("height=x"),
                "height \"x\" is not a whole number of pixels",
            ),
            (
                parse("dpr=x"),
                "dpr \"x\" is not a number with at most two decimals, or auto",
            ),
            (
                parse("fit=x"),
                "fit \"x\" is not scale-down, contain, cover or fill",
            ),
            (parse("quality=x"), "quality \"x\" is not a whole number"),
            (
                parse("format=x"),
                "format \"x\" is not auto, avif, webp, jpeg or jpg",
            ),
            (parse("quality=500"), "quality 500 is outside 1 to 100"),
            (
                parse("width=8000&height=7000"),
                "width 8000 by height 7000 is more than 50000000 pixels",
            ),
            (
                parse("fit=cover"),
                "fit cover needs both a width and a height",
            ),
        ];
        for (got, want) in messages {
            assert_eq!(got.unwrap_err().to_string(), want);
        }
    }

    #[test]
    fn a_long_value_is_cut_in_the_error() {
        let value = "é".repeat(100);
        let Err(OptionError::Invalid { value: cut, .. }) = parse(&format!("fit={value}")) else {
            panic!()
        };
        assert!(cut.len() <= 64 && value.starts_with(&cut) && !cut.is_empty());
    }

    #[test]
    fn the_pixel_ratio_multiplies_both_sides() {
        let o = opts("width=400&height=300&dpr=2");
        assert_eq!((o.width(), o.height()), (Some(800), Some(600)));
        let o = opts("width=333&dpr=1.5");
        assert_eq!(o.width(), Some(500));
        assert_eq!(o.to_query(), "width=500&format=auto");
    }

    #[test]
    fn a_ratio_past_the_limits_scales_the_box_down_keeping_its_shape() {
        let o = opts("width=6000&height=3000&dpr=2");
        let (w, h) = (o.width().unwrap(), o.height().unwrap());
        assert!(
            w <= 8192 && u64::from(w) * u64::from(h) <= 50_000_000,
            "{w}x{h}"
        );
        assert!((f64::from(w) / f64::from(h) - 2.0).abs() < 0.01);
        assert_eq!(opts("width=8192&dpr=4").width(), Some(8192));
        assert_eq!(opts("height=5000&dpr=3").height(), Some(8192));
        // A sliver keeps at least one pixel.
        let o = opts("width=8192&height=1&dpr=4");
        assert_eq!((o.width(), o.height()), (Some(8192), Some(1)));
    }

    #[test]
    fn auto_width_takes_the_client_hint_in_device_pixels() {
        let o = with(
            &[("sec-ch-width", "640"), ("width", "320")],
            "width=auto&dpr=2",
        );
        assert_eq!(o.width(), Some(640));
        assert_eq!(
            o.vary(),
            vec![
                ACCEPT,
                HeaderName::from_static("sec-ch-width"),
                HeaderName::from_static("width")
            ]
        );
        assert_eq!(with(&[("width", " 320 ")], "width=auto").width(), Some(320));
        // A hint that does not parse is skipped for the next one.
        assert_eq!(
            with(&[("sec-ch-width", "wide"), ("width", "320")], "width=auto").width(),
            Some(320)
        );
        assert_eq!(with(&[("sec-ch-width", "0")], "width=auto").width(), None);
        assert_eq!(
            with(&[("sec-ch-width", "100000")], "width=auto").width(),
            Some(8192)
        );
    }

    #[test]
    fn auto_width_without_a_hint_leaves_the_size_and_softens_the_fit() {
        let o = opts("width=auto&height=200&fit=cover&format=avif");
        assert_eq!(o.width(), None);
        assert_eq!(o.height(), Some(200));
        assert_eq!(o.fit(), Fit::ScaleDown);
        assert_eq!(o.to_query(), "height=200&format=avif");
        let o = with(
            &[("sec-ch-width", "300")],
            "width=auto&height=200&fit=cover",
        );
        assert_eq!((o.width(), o.fit()), (Some(300), Fit::Cover));
    }

    #[test]
    fn auto_dpr_takes_the_hint_rounded_and_held_to_one_to_four() {
        let cases = [
            ("2", 200),
            ("2.625", 263),
            ("1.333", 133),
            ("0.75", 75),
            ("9", 400),
            ("1.0", 100),
            ("bad", 100),
            ("0", 100),
            ("2.", 100),
            ("1.2345", 100),
        ];
        for (hint, want) in cases {
            let o = with(&[("sec-ch-dpr", hint)], "height=100&dpr=auto&format=jpeg");
            let want = (100 * want.clamp(100, 400) as u64).div_ceil(100) as u32;
            assert_eq!(o.height(), Some(want), "{hint}");
        }
        let o = with(&[("dpr", "3")], "height=100&dpr=AUTO&format=jpeg");
        assert_eq!(o.height(), Some(300));
        assert_eq!(
            o.vary(),
            vec![
                HeaderName::from_static("sec-ch-dpr"),
                HeaderName::from_static("dpr")
            ]
        );
    }

    #[test]
    fn origin_query_keeps_everything_but_the_image_parameters() {
        assert_eq!(
            origin_query("v=3&width=800&b&format=webp&fit=cover&c=4"),
            "v=3&b&c=4"
        );
        assert_eq!(origin_query("width=1&height=2&dpr=2&quality=3"), "");
        assert_eq!(origin_query("&&a=1&"), "a=1");
        assert_eq!(origin_query("w=1&Width=2"), "w=1&Width=2");
    }

    #[test]
    fn limits_of_zero_are_taken_as_one() {
        let limits = Limits {
            max_dimension: 0,
            max_output_pixels: 0,
        };
        let o = ImageOptions::parse("width=1&height=1", &HeaderMap::new(), &limits)
            .unwrap()
            .unwrap();
        assert_eq!((o.width(), o.height()), (Some(1), Some(1)));
    }

    proptest! {
        /// Whatever is asked, the options are inside the limits, and their
        /// canonical query parses back to the same output.
        #[test]
        fn canonical_query_round_trips(
            w in proptest::option::of(prop_oneof![Just("auto".to_owned()), (1u32..9000).prop_map(|v| v.to_string())]),
            h in proptest::option::of(1u32..9000),
            dpr in proptest::option::of(prop_oneof![Just("auto".to_owned()), (100u32..=400).prop_map(|d| format!("{}.{:02}", d / 100, d % 100))]),
            fit in 0usize..4,
            q in proptest::option::of(1u8..=100),
            fmt in 0usize..4,
            hint_w in proptest::option::of(0u32..20000),
            hint_dpr in proptest::option::of(0u32..5000),
            max_dimension in 1u32..9000,
            max_output_pixels in 1u64..80_000_000,
        ) {
            let mut parts = Vec::new();
            if let Some(w) = &w { parts.push(format!("width={w}")); }
            if let Some(h) = h { parts.push(format!("height={h}")); }
            if let Some(d) = &dpr { parts.push(format!("dpr={d}")); }
            parts.push(format!("fit={}", Fit::ALL[fit].as_str()));
            if let Some(q) = q { parts.push(format!("quality={q}")); }
            parts.push(format!("format={}", ["auto", "avif", "webp", "jpg"][fmt]));
            let query = parts.join("&");
            let mut headers = HeaderMap::new();
            if let Some(v) = hint_w { headers.insert("sec-ch-width", v.into()); }
            if let Some(v) = hint_dpr { headers.insert("dpr", HeaderValue::from_str(&format!("{}.{:03}", v / 1000, v % 1000)).unwrap()); }
            let limits = Limits { max_dimension, max_output_pixels };
            match ImageOptions::parse(&query, &headers, &limits) {
                Ok(Some(o)) => {
                    prop_assert!(o.width().is_none_or(|v| v >= 1 && v <= max_dimension));
                    prop_assert!(o.height().is_none_or(|v| v >= 1 && v <= max_dimension));
                    if let (Some(a), Some(b)) = (o.width(), o.height()) {
                        prop_assert!(u64::from(a) * u64::from(b) <= max_output_pixels);
                    }
                    let again = ImageOptions::parse(&o.to_query(), &HeaderMap::new(), &limits).unwrap().unwrap();
                    prop_assert_eq!(again.to_query(), o.to_query());
                    prop_assert_eq!((again.width(), again.height(), again.fit(), again.quality(), again.format()),
                        (o.width(), o.height(), o.fit(), o.quality(), o.format()));
                }
                Ok(None) => prop_assert!(false, "an image query read as none"),
                Err(e) => prop_assert!(!e.to_string().is_empty()),
            }
        }
    }
}
