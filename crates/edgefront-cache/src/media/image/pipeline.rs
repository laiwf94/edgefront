//! Decoding and resizing: the first two stages of a transform, from the
//! bytes of a cached source image to the pixels an encoder writes out.
//!
//! [`Pipeline::transform`] runs a transform on tokio's blocking threads,
//! bounded twice over: at most [`PoolConfig::workers`] transforms run at
//! once, and at most [`PoolConfig::queue`] more wait for a worker. A
//! request beyond that is refused at once with [`Refusal::Busy`] rather
//! than queued, so a burst of image requests can neither take every core
//! nor pile up memory in decoded sources; the caller serves the original.
//! A caller that gives up while queued gives its place back; one that gives
//! up while its transform runs leaves the worker busy until it finishes,
//! so the bound holds for the work, not just the callers.
//!
//! Each transform is held to a [`Budget`]:
//!
//! - **pixels**: the source's dimensions are read from its header before
//!   anything is decoded, and a source over `max_source_pixels` (50
//!   megapixels by default) is refused without allocating its pixels. The
//!   decoder is also given an allocation limit of four bytes a pixel of
//!   that budget plus 64 MiB, for a header that lies about its size.
//! - **CPU**: the transform's thread CPU time is read after each stage,
//!   and once it is over `cpu` (200 ms by default) the transform is
//!   refused with [`Refusal::CpuBudget`] and its pixels dropped. A stage is
//!   not interrupted, so a refused transform has spent its budget plus at
//!   most one stage; what the budget bounds is the work done on a source
//!   that is too costly, not the latency of one stage. Thread CPU time is
//!   read from `/proc/thread-self/schedstat`, which the kernel keeps in
//!   nanoseconds and brings up to date at each scheduler tick, so it lags
//!   by at most a tick (4 ms at 250 Hz), 2% of the default budget. Where
//!   that file cannot be read (not Linux), wall time on the worker stands
//!   in, which is never less than the CPU time.
//!
//! The stages:
//!
//! 1. **Decode** JPEG, PNG or WebP, recognised by their magic bytes, with
//!    the `image` crate. Anything else is [`Refusal::Unsupported`], and a
//!    file its decoder rejects is [`Refusal::Malformed`]. The pixels become
//!    8-bit RGB, or RGBA when the source has an alpha channel; greyscale
//!    and 16-bit sources are converted.
//! 2. **Resize** to the [`Plan`] the options give, with
//!    `fast_image_resize`'s Lanczos3 convolution, alpha premultiplied so
//!    transparent pixels do not bleed their colour into opaque ones. `cover`
//!    crops the source around its centre to the box's aspect ratio before
//!    resizing. A plan equal to the source's size skips the stage.
//! 3. **Orient** by the source's EXIF orientation, after resizing so a
//!    rotation moves the smaller image. The plan is made in the oriented
//!    frame, so `width=800` is the width the client sees.
//!
//! 4. **Encode** to the output format ([`super::encode`]), on the same
//!    worker and within the same budget: [`Pipeline::render`] runs all
//!    four stages and checks the budget again at the end, as the encoder
//!    is the costliest stage for AVIF. [`Pipeline::transform`] stops
//!    before it, at the pixels.

use std::fmt;
use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use bytes::Bytes;
use fast_image_resize as fr;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader};
use tokio::sync::Semaphore;

use super::encode::{self, EncodeConfig, EncodeError, Encoded};
use super::options::{Fit, Format, ImageOptions, Limits};

/// What one transform may spend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// The most pixels a source may have, read from its header before it
    /// is decoded.
    pub max_source_pixels: u64,
    /// The most thread CPU time a transform may use, checked after each
    /// stage.
    pub cpu: Duration,
}

impl Default for Budget {
    /// 50 megapixels and 200 ms.
    fn default() -> Self {
        Budget {
            max_source_pixels: 50_000_000,
            cpu: Duration::from_millis(200),
        }
    }
}

impl Budget {
    /// The decoder's allocation limit: an RGBA buffer of the largest
    /// source allowed plus 64 MiB for the decoder's own state.
    fn max_alloc(&self) -> u64 {
        self.max_source_pixels
            .saturating_mul(4)
            .saturating_add(64 << 20)
    }
}

/// The size of the worker pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolConfig {
    /// Transforms that run at once. At least 1.
    pub workers: usize,
    /// Transforms that may wait for a worker; past that a request is
    /// refused as [`Refusal::Busy`].
    pub queue: usize,
}

impl Default for PoolConfig {
    /// A worker per core, and four waiting for each.
    fn default() -> Self {
        let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
        PoolConfig {
            workers,
            queue: workers * 4,
        }
    }
}

/// A source format the pipeline decodes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceFormat {
    Jpeg,
    Png,
    Webp,
}

impl SourceFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            SourceFormat::Jpeg => "jpeg",
            SourceFormat::Png => "png",
            SourceFormat::Webp => "webp",
        }
    }

    fn from_image(format: ImageFormat) -> Option<SourceFormat> {
        match format {
            ImageFormat::Jpeg => Some(SourceFormat::Jpeg),
            ImageFormat::Png => Some(SourceFormat::Png),
            ImageFormat::WebP => Some(SourceFormat::Webp),
            _ => None,
        }
    }
}

/// How a frame's pixels are laid out: 8 bits a channel, row by row, no
/// padding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Rgb8,
    /// Straight (not premultiplied) alpha.
    Rgba8,
}

impl Layout {
    pub fn bytes_per_pixel(self) -> usize {
        match self {
            Layout::Rgb8 => 3,
            Layout::Rgba8 => 4,
        }
    }

    fn resize_type(self) -> fr::PixelType {
        match self {
            Layout::Rgb8 => fr::PixelType::U8x3,
            Layout::Rgba8 => fr::PixelType::U8x4,
        }
    }
}

/// Decoded pixels.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    width: u32,
    height: u32,
    layout: Layout,
    pixels: Vec<u8>,
}

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame")
            .field("width", &self.width)
            .field("height", &self.height)
            .field("layout", &self.layout)
            .field("bytes", &self.pixels.len())
            .finish()
    }
}

impl Frame {
    /// A frame of `width` by `height` pixels laid out as `layout`, or
    /// `None` when a side is zero or `pixels` is not exactly
    /// `width * height * bytes_per_pixel` bytes.
    pub fn new(width: u32, height: u32, layout: Layout, pixels: Vec<u8>) -> Option<Frame> {
        let want = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(layout.bytes_per_pixel())?;
        (width > 0 && height > 0 && pixels.len() == want).then_some(Frame {
            width,
            height,
            layout,
            pixels,
        })
    }

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    /// `width * height * bytes_per_pixel` bytes.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn into_pixels(self) -> Vec<u8> {
        self.pixels
    }

    /// The pixel at `(x, y)`, one byte a channel.
    pub fn pixel(&self, x: u32, y: u32) -> &[u8] {
        let bpp = self.layout.bytes_per_pixel();
        let at = (y as usize * self.width as usize + x as usize) * bpp;
        &self.pixels[at..at + bpp]
    }

    fn into_image(self) -> DynamicImage {
        let (w, h) = (self.width, self.height);
        match self.layout {
            Layout::Rgb8 => DynamicImage::ImageRgb8(
                image::RgbImage::from_raw(w, h, self.pixels).expect("a frame holds w*h*3 bytes"),
            ),
            Layout::Rgba8 => DynamicImage::ImageRgba8(
                image::RgbaImage::from_raw(w, h, self.pixels).expect("a frame holds w*h*4 bytes"),
            ),
        }
    }

    pub(crate) fn from_image(image: DynamicImage) -> Frame {
        let (width, height) = (image.width(), image.height());
        if image.color().has_alpha() {
            Frame {
                width,
                height,
                layout: Layout::Rgba8,
                pixels: image.into_rgba8().into_raw(),
            }
        } else {
            Frame {
                width,
                height,
                layout: Layout::Rgb8,
                pixels: image.into_rgb8().into_raw(),
            }
        }
    }
}

/// A decoded, resized and oriented image, ready to encode.
#[derive(Debug)]
pub struct Transformed {
    pub frame: Frame,
    pub source: SourceFormat,
    /// The source's size as the client sees it, after its orientation.
    pub source_width: u32,
    pub source_height: u32,
    /// The thread CPU time the transform used.
    pub cpu: Duration,
}

/// An encoded transform: the image to serve.
#[derive(Debug)]
pub struct Rendered {
    pub image: Encoded,
    pub source: SourceFormat,
    /// The source's size as the client sees it, after its orientation.
    pub source_width: u32,
    pub source_height: u32,
    /// The thread CPU time the transform used, encoding included.
    pub cpu: Duration,
}

/// The stage a CPU budget ran out in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Decode,
    Resize,
    Encode,
}

impl Stage {
    pub fn as_str(self) -> &'static str {
        match self {
            Stage::Decode => "decode",
            Stage::Resize => "resize",
            Stage::Encode => "encode",
        }
    }
}

/// Why a transform was not made. Every refusal is served the original.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// Every worker was busy and the queue full.
    Busy,
    /// The source is not a JPEG, PNG or WebP, or uses a feature of one its
    /// decoder does not support.
    Unsupported,
    /// The source's header gives more pixels than the budget allows.
    TooManyPixels { width: u32, height: u32, max: u64 },
    /// The decoder needed more memory than its limit.
    Memory,
    /// The decoder rejected the source.
    Malformed(String),
    /// The transform used more CPU time than its budget by the end of
    /// `stage`.
    CpuBudget {
        stage: Stage,
        spent: Duration,
        budget: Duration,
    },
    /// The encoder failed on the transformed pixels.
    Encode(EncodeError),
    /// The worker did not finish: it panicked, or the runtime shut down.
    Failed,
}

impl Refusal {
    /// A short label for metrics.
    pub fn reason(&self) -> &'static str {
        match self {
            Refusal::Busy => "busy",
            Refusal::Unsupported => "unsupported",
            Refusal::TooManyPixels { .. } => "pixels",
            Refusal::Memory => "memory",
            Refusal::Malformed(_) => "malformed",
            Refusal::CpuBudget { .. } => "cpu",
            Refusal::Encode(_) => "encode",
            Refusal::Failed => "failed",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Busy => f.write_str("every image worker is busy and the queue is full"),
            Refusal::Unsupported => f.write_str("the source is not an image the pipeline decodes"),
            Refusal::TooManyPixels { width, height, max } => write!(
                f,
                "the source is {width}x{height}, over the budget of {max} pixels"
            ),
            Refusal::Memory => f.write_str("decoding the source needs more memory than its limit"),
            Refusal::Malformed(why) => write!(f, "the source does not decode: {why}"),
            Refusal::CpuBudget {
                stage,
                spent,
                budget,
            } => write!(
                f,
                "the transform used {} us of CPU by the end of {}, over its budget of {} us",
                spent.as_micros(),
                stage.as_str(),
                budget.as_micros()
            ),
            Refusal::Encode(e) => e.fmt(f),
            Refusal::Failed => f.write_str("the image worker did not finish"),
        }
    }
}

impl std::error::Error for Refusal {}

/// The output size of a transform, in the source's oriented frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    pub width: u32,
    pub height: u32,
    /// Whether the source is cropped around its centre to the output's
    /// aspect ratio (`cover`).
    pub crop: bool,
}

impl Plan {
    /// The size `options` give a `source_width` by `source_height` image.
    ///
    /// `scale-down` and `contain` keep the aspect ratio, fitting the image
    /// inside whichever of the width and height are given; `scale-down`
    /// never enlarges. `cover` and `fill` are exactly the box, which they
    /// always have. With no width or height the output is the source's
    /// size. Whatever the fit, the output is at least one pixel a side and
    /// within `limits`: a size over them is scaled down, keeping its shape.
    pub fn new(
        source_width: u32,
        source_height: u32,
        options: &ImageOptions,
        limits: &Limits,
    ) -> Plan {
        let (sw, sh) = (
            f64::from(source_width.max(1)),
            f64::from(source_height.max(1)),
        );
        let fit = options.fit();
        let (w, h, crop) = match (fit, options.width(), options.height()) {
            (Fit::Cover, Some(w), Some(h)) => (f64::from(w), f64::from(h), true),
            (Fit::Fill, Some(w), Some(h)) => (f64::from(w), f64::from(h), false),
            (_, width, height) => {
                let by_width = width.map(|w| f64::from(w) / sw);
                let by_height = height.map(|h| f64::from(h) / sh);
                let mut scale = match (by_width, by_height) {
                    (Some(a), Some(b)) => a.min(b),
                    (Some(a), None) | (None, Some(a)) => a,
                    (None, None) => 1.0,
                };
                if fit == Fit::ScaleDown {
                    scale = scale.min(1.0);
                }
                (sw * scale, sh * scale, false)
            }
        };
        // Within the limits, keeping the shape.
        let max_side = f64::from(limits.max_dimension.max(1));
        let max_pixels = limits.max_output_pixels.max(1) as f64;
        let over = (w / max_side)
            .max(h / max_side)
            .max((w * h / max_pixels).sqrt())
            .max(1.0);
        let side = |v: f64| (v / over).round().clamp(1.0, max_side) as u32;
        let (mut width, mut height) = (side(w), side(h));
        // Rounding each side up can still leave the area a pixel row over.
        while u64::from(width) * u64::from(height) > limits.max_output_pixels.max(1) {
            if width >= height {
                width -= 1;
            } else {
                height -= 1;
            }
        }
        Plan {
            width,
            height,
            crop,
        }
    }
}

/// The image worker pool and the budgets its transforms are held to.
/// Cloning gives another handle to the same pool.
#[derive(Clone)]
pub struct Pipeline {
    inner: Arc<Inner>,
}

struct Inner {
    workers: Arc<Semaphore>,
    /// Transforms admitted: running or waiting for a worker.
    admitted: AtomicUsize,
    capacity: usize,
    budget: Budget,
    limits: Limits,
    encoder: EncodeConfig,
}

impl fmt::Debug for Pipeline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pipeline")
            .field("in_flight", &self.in_flight())
            .field("capacity", &self.inner.capacity)
            .field("budget", &self.inner.budget)
            .field("limits", &self.inner.limits)
            .field("encoder", &self.inner.encoder)
            .finish()
    }
}

/// A transform's place in the pool, given back when dropped.
struct Place(Arc<Inner>);

impl Drop for Place {
    fn drop(&mut self) {
        self.0.admitted.fetch_sub(1, Ordering::AcqRel);
    }
}

impl Pipeline {
    /// A pool with the default encoder settings.
    pub fn new(pool: PoolConfig, budget: Budget, limits: Limits) -> Pipeline {
        Pipeline::with_encoder(pool, budget, limits, EncodeConfig::default())
    }

    pub fn with_encoder(
        pool: PoolConfig,
        budget: Budget,
        limits: Limits,
        encoder: EncodeConfig,
    ) -> Pipeline {
        let workers = pool.workers.max(1);
        Pipeline {
            inner: Arc::new(Inner {
                workers: Arc::new(Semaphore::new(workers)),
                admitted: AtomicUsize::new(0),
                capacity: workers.saturating_add(pool.queue),
                budget,
                limits,
                encoder,
            }),
        }
    }

    pub fn budget(&self) -> &Budget {
        &self.inner.budget
    }

    pub fn limits(&self) -> &Limits {
        &self.inner.limits
    }

    pub fn encoder(&self) -> &EncodeConfig {
        &self.inner.encoder
    }

    /// Transforms running or waiting for a worker.
    pub fn in_flight(&self) -> usize {
        self.inner.admitted.load(Ordering::Acquire)
    }

    /// Takes a place in the pool, or `None` when it is full.
    fn admit(&self) -> Option<Place> {
        // A compare-exchange loop: fetch_update is deprecated on newer
        // toolchains, and its replacement is newer than the MSRV.
        let admitted = &self.inner.admitted;
        let mut n = admitted.load(Ordering::Acquire);
        loop {
            if n >= self.inner.capacity {
                return None;
            }
            match admitted.compare_exchange_weak(n, n + 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => return Some(Place(self.inner.clone())),
                Err(now) => n = now,
            }
        }
    }

    /// Decodes `source`, resizes it as `options` ask and orients it, on a
    /// worker of the pool. Refused at once with [`Refusal::Busy`] when the
    /// pool and its queue are full.
    pub async fn transform(
        &self,
        source: Bytes,
        options: ImageOptions,
    ) -> Result<Transformed, Refusal> {
        self.on_worker(move |this| this.transform_blocking(&source, &options))
            .await
    }

    /// Decodes `source`, resizes it as `options` ask, orients it and
    /// encodes it as `format`, on a worker of the pool. The format is the
    /// one [`encode::negotiate`] chose for the request; the quality is the
    /// options' or the format's default.
    pub async fn render(
        &self,
        source: Bytes,
        options: ImageOptions,
        format: Format,
    ) -> Result<Rendered, Refusal> {
        self.on_worker(move |this| this.render_blocking(&source, &options, format))
            .await
    }

    /// Runs `work` on a worker of the pool, or refuses it at once when the
    /// pool and its queue are full.
    async fn on_worker<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Pipeline) -> Result<T, Refusal> + Send + 'static,
    ) -> Result<T, Refusal> {
        let place = self.admit().ok_or(Refusal::Busy)?;
        let worker = self
            .inner
            .workers
            .clone()
            .acquire_owned()
            .await
            .expect("the pool's semaphore is never closed");
        let this = self.clone();
        tokio::task::spawn_blocking(move || {
            let _held = (place, worker);
            work(&this)
        })
        .await
        .unwrap_or(Err(Refusal::Failed))
    }

    /// The transform itself, on the calling thread and outside the pool's
    /// bounds; [`Pipeline::transform`] runs this on a worker.
    pub fn transform_blocking(
        &self,
        source: &[u8],
        options: &ImageOptions,
    ) -> Result<Transformed, Refusal> {
        self.transform_on(&CpuClock::start(), source, options)
    }

    /// [`Pipeline::render`] on the calling thread and outside the pool's
    /// bounds.
    pub fn render_blocking(
        &self,
        source: &[u8],
        options: &ImageOptions,
        format: Format,
    ) -> Result<Rendered, Refusal> {
        let clock = CpuClock::start();
        let transformed = self.transform_on(&clock, source, options)?;
        let image = encode::encode(
            &transformed.frame,
            format,
            options.quality(),
            &self.inner.encoder,
        )
        .map_err(Refusal::Encode)?;
        drop(transformed.frame);
        clock.check(Stage::Encode, self.inner.budget.cpu)?;
        Ok(Rendered {
            image,
            source: transformed.source,
            source_width: transformed.source_width,
            source_height: transformed.source_height,
            cpu: clock.spent(),
        })
    }

    fn transform_on(
        &self,
        clock: &CpuClock,
        source: &[u8],
        options: &ImageOptions,
    ) -> Result<Transformed, Refusal> {
        let budget = &self.inner.budget;

        let mut reader = ImageReader::new(Cursor::new(source))
            .with_guessed_format()
            .expect("reading from memory does not fail");
        let format = reader
            .format()
            .and_then(SourceFormat::from_image)
            .ok_or(Refusal::Unsupported)?;
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(budget.max_alloc());
        reader.limits(limits);
        let mut decoder = reader.into_decoder().map_err(refusal)?;
        let (width, height) = decoder.dimensions();
        if u64::from(width) * u64::from(height) > budget.max_source_pixels {
            return Err(Refusal::TooManyPixels {
                width,
                height,
                max: budget.max_source_pixels,
            });
        }
        // An orientation that does not parse is no orientation.
        let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
        let decoded = DynamicImage::from_decoder(decoder).map_err(refusal)?;
        let frame = Frame::from_image(decoded);
        clock.check(Stage::Decode, budget.cpu)?;

        let swaps = matches!(
            orientation,
            Orientation::Rotate90
                | Orientation::Rotate270
                | Orientation::Rotate90FlipH
                | Orientation::Rotate270FlipH
        );
        let (source_width, source_height) = if swaps {
            (height, width)
        } else {
            (width, height)
        };
        let plan = Plan::new(source_width, source_height, options, &self.inner.limits);
        let (w, h) = if swaps {
            (plan.height, plan.width)
        } else {
            (plan.width, plan.height)
        };
        let frame = if (w, h) == (width, height) {
            frame
        } else {
            resize(frame, w, h, plan.crop)
        };
        clock.check(Stage::Resize, budget.cpu)?;

        let frame = if orientation == Orientation::NoTransforms {
            frame
        } else {
            let mut image = frame.into_image();
            image.apply_orientation(orientation);
            Frame::from_image(image)
        };
        Ok(Transformed {
            frame,
            source: format,
            source_width,
            source_height,
            cpu: clock.spent(),
        })
    }
}

fn refusal(e: ImageError) -> Refusal {
    match e {
        ImageError::Limits(_) => Refusal::Memory,
        ImageError::Unsupported(_) => Refusal::Unsupported,
        e => Refusal::Malformed(e.to_string()),
    }
}

/// `frame` resized to `width` by `height`, its centre cropped to that
/// aspect ratio first when `crop` is set.
fn resize(frame: Frame, width: u32, height: u32, crop: bool) -> Frame {
    let layout = frame.layout;
    let pixel_type = layout.resize_type();
    let src = fr::images::Image::from_vec_u8(frame.width, frame.height, frame.pixels, pixel_type)
        .expect("a frame holds a whole buffer of u8 channels");
    let mut dst = fr::images::Image::new(width, height, pixel_type);
    let mut options = fr::ResizeOptions::new()
        .resize_alg(fr::ResizeAlg::Convolution(fr::FilterType::Lanczos3))
        .use_alpha(layout == Layout::Rgba8);
    if crop {
        options = options.fit_into_destination(Some((0.5, 0.5)));
    }
    fr::Resizer::new()
        .resize(&src, &mut dst, &options)
        .expect("source and destination share a pixel type");
    Frame {
        width,
        height,
        layout,
        pixels: dst.into_vec(),
    }
}

/// The CPU time the current thread has used since [`CpuClock::start`].
struct CpuClock {
    cpu: Option<Duration>,
    wall: Instant,
}

impl CpuClock {
    fn start() -> CpuClock {
        CpuClock {
            cpu: thread_cpu_time(),
            wall: Instant::now(),
        }
    }

    fn spent(&self) -> Duration {
        match (self.cpu, thread_cpu_time()) {
            (Some(start), Some(now)) => now.saturating_sub(start),
            _ => self.wall.elapsed(),
        }
    }

    fn check(&self, stage: Stage, budget: Duration) -> Result<(), Refusal> {
        let spent = self.spent();
        if spent > budget {
            return Err(Refusal::CpuBudget {
                stage,
                spent,
                budget,
            });
        }
        Ok(())
    }
}

/// The calling thread's CPU time: the first field of its schedstat, in
/// nanoseconds.
fn thread_cpu_time() -> Option<Duration> {
    let stat = std::fs::read_to_string("/proc/thread-self/schedstat").ok()?;
    parse_schedstat(&stat)
}

fn parse_schedstat(stat: &str) -> Option<Duration> {
    let ns = stat.split_ascii_whitespace().next()?.parse().ok()?;
    Some(Duration::from_nanos(ns))
}

#[cfg(test)]
mod tests {
    use super::*;
    use http::HeaderMap;
    use image::{ImageEncoder, Rgb, RgbImage, Rgba, RgbaImage};
    use proptest::prelude::*;
    use std::future::Future;
    use std::task::{Context, Waker};

    fn options(query: &str) -> ImageOptions {
        ImageOptions::parse(query, &HeaderMap::new(), &Limits::default())
            .unwrap()
            .unwrap()
    }

    fn plan(sw: u32, sh: u32, query: &str) -> (u32, u32, bool) {
        let p = Plan::new(sw, sh, &options(query), &Limits::default());
        (p.width, p.height, p.crop)
    }

    #[test]
    fn plans_scale_down_without_enlarging() {
        assert_eq!(plan(1600, 1200, "width=800"), (800, 600, false));
        assert_eq!(plan(1600, 1200, "height=300"), (400, 300, false));
        assert_eq!(plan(1600, 1200, "width=800&height=300"), (400, 300, false));
        assert_eq!(plan(1600, 1200, "width=3200"), (1600, 1200, false));
        assert_eq!(plan(1600, 1200, "format=webp"), (1600, 1200, false));
        // Rounded to the nearest pixel, never below one.
        assert_eq!(plan(1000, 3, "width=100"), (100, 1, false));
        assert_eq!(plan(3, 1000, "width=1"), (1, 333, false));
    }

    #[test]
    fn plans_contain_cover_and_fill() {
        assert_eq!(plan(400, 300, "width=800&fit=contain"), (800, 600, false));
        assert_eq!(
            plan(400, 300, "width=800&height=800&fit=contain"),
            (800, 600, false)
        );
        assert_eq!(
            plan(1600, 1200, "width=500&height=500&fit=cover"),
            (500, 500, true)
        );
        assert_eq!(
            plan(100, 100, "width=500&height=200&fit=cover"),
            (500, 200, true)
        );
        assert_eq!(
            plan(1600, 1200, "width=500&height=100&fit=fill"),
            (500, 100, false)
        );
    }

    #[test]
    fn plans_stay_within_the_limits() {
        // A source wider than the limit, with no size asked for.
        assert_eq!(plan(10_000, 100, "format=jpeg"), (8192, 82, false));
        // Enlarging a tall, thin source by its width.
        assert_eq!(plan(10, 1000, "width=1000&fit=contain"), (82, 8192, false));
        let limits = Limits {
            max_dimension: 8192,
            max_output_pixels: 1_000_000,
        };
        let p = Plan::new(4000, 3000, &options("format=jpeg"), &limits);
        assert_eq!((p.width, p.height), (1154, 866));
        assert!(u64::from(p.width) * u64::from(p.height) <= 1_000_000);
    }

    proptest! {
        #[test]
        fn plans_are_bounded_and_keep_shape(
            sw in 1u32..20_000,
            sh in 1u32..20_000,
            w in proptest::option::of(1u32..=8192),
            h in proptest::option::of(1u32..=8192),
            fit in 0usize..4,
            max_dimension in 1u32..=8192,
            max_pixels in 1u64..=50_000_000,
        ) {
            let limits = Limits { max_dimension, max_output_pixels: max_pixels };
            let fit = Fit::ALL[fit];
            let mut query = vec![format!("fit={}", fit.as_str()), "format=webp".to_string()];
            query.extend(w.map(|w| format!("width={w}")));
            query.extend(h.map(|h| format!("height={h}")));
            let Ok(Some(o)) = ImageOptions::parse(&query.join("&"), &HeaderMap::new(), &limits) else {
                return Ok(());
            };
            let p = Plan::new(sw, sh, &o, &limits);
            prop_assert!(p.width >= 1 && p.height >= 1);
            prop_assert!(p.width <= max_dimension && p.height <= max_dimension);
            prop_assert!(u64::from(p.width) * u64::from(p.height) <= max_pixels);
            match o.fit() {
                Fit::Cover | Fit::Fill => {
                    prop_assert_eq!((Some(p.width), Some(p.height)), (o.width(), o.height()));
                }
                fit => {
                    if fit == Fit::ScaleDown {
                        prop_assert!(p.width <= sw && p.height <= sh);
                    }
                    if let Some(w) = o.width() { prop_assert!(p.width <= w); }
                    if let Some(h) = o.height() { prop_assert!(p.height <= h); }
                    // The aspect ratio, to within a pixel's rounding on
                    // either side, unless a side is held at its floor of
                    // one pixel.
                    let (pw, ph) = (f64::from(p.width), f64::from(p.height));
                    let ratio = f64::from(sw) / f64::from(sh);
                    if p.width > 1 && p.height > 1 {
                        prop_assert!((pw + 1.0) / (ph - 1.0) >= ratio);
                        prop_assert!((pw - 1.0) / (ph + 1.0) <= ratio);
                    }
                }
            }
        }
    }

    /// The default budget with room for slow builds (debug, coverage,
    /// ThreadSanitizer), for tests of anything but the CPU budget, which
    /// `refuses_a_transform_over_its_cpu_budget` holds to its own.
    fn roomy() -> Budget {
        Budget {
            cpu: Duration::from_secs(60),
            ..Budget::default()
        }
    }

    fn pipeline(budget: Budget) -> Pipeline {
        Pipeline::new(
            PoolConfig {
                workers: 2,
                queue: 2,
            },
            budget,
            Limits::default(),
        )
    }

    /// Three vertical bands: red, green and blue.
    fn bands(width: u32, height: u32) -> RgbImage {
        RgbImage::from_fn(width, height, |x, _| match x * 3 / width {
            0 => Rgb([255, 0, 0]),
            1 => Rgb([0, 255, 0]),
            _ => Rgb([0, 0, 255]),
        })
    }

    fn jpeg(image: &RgbImage) -> Vec<u8> {
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90)
            .write_image(
                image.as_raw(),
                image.width(),
                image.height(),
                image::ExtendedColorType::Rgb8,
            )
            .unwrap();
        out
    }

    fn png(image: &DynamicImage) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn near(pixel: &[u8], want: [u8; 3]) -> bool {
        pixel.iter().zip(want).all(|(&a, b)| a.abs_diff(b) <= 24)
    }

    #[test]
    fn resizes_a_jpeg_to_the_asked_width() {
        let p = pipeline(roomy());
        let t = p
            .transform_blocking(&jpeg(&bands(600, 300)), &options("width=300"))
            .unwrap();
        assert_eq!(t.source, SourceFormat::Jpeg);
        assert_eq!((t.source_width, t.source_height), (600, 300));
        assert_eq!((t.frame.width(), t.frame.height()), (300, 150));
        assert_eq!(t.frame.layout(), Layout::Rgb8);
        assert_eq!(t.frame.pixels().len(), 300 * 150 * 3);
        assert!(near(t.frame.pixel(20, 75), [255, 0, 0]));
        assert!(near(t.frame.pixel(150, 75), [0, 255, 0]));
        assert!(near(t.frame.pixel(280, 75), [0, 0, 255]));
    }

    #[test]
    fn keeps_the_source_size_when_none_is_asked() {
        let p = pipeline(roomy());
        let source = bands(90, 30);
        let t = p
            .transform_blocking(
                &png(&DynamicImage::ImageRgb8(source.clone())),
                &options("format=avif"),
            )
            .unwrap();
        assert_eq!(t.source, SourceFormat::Png);
        assert_eq!(t.frame.into_pixels(), source.into_raw());
    }

    #[test]
    fn cover_crops_around_the_centre() {
        let p = pipeline(roomy());
        let t = p
            .transform_blocking(
                &png(&DynamicImage::ImageRgb8(bands(300, 100))),
                &options("width=50&height=50&fit=cover"),
            )
            .unwrap();
        assert_eq!((t.frame.width(), t.frame.height()), (50, 50));
        // Only the green band is left.
        for x in [0, 25, 49] {
            assert!(near(t.frame.pixel(x, 25), [0, 255, 0]), "{x}");
        }
        // fill keeps all three bands, squeezed.
        let t = p
            .transform_blocking(
                &png(&DynamicImage::ImageRgb8(bands(300, 100))),
                &options("width=60&height=60&fit=fill"),
            )
            .unwrap();
        assert!(near(t.frame.pixel(2, 30), [255, 0, 0]));
        assert!(near(t.frame.pixel(57, 30), [0, 0, 255]));
    }

    #[test]
    fn keeps_alpha_without_bleeding_colour() {
        // Opaque white on the left, fully transparent red on the right.
        let source = RgbaImage::from_fn(200, 100, |x, _| {
            if x < 100 {
                Rgba([255, 255, 255, 255])
            } else {
                Rgba([255, 0, 0, 0])
            }
        });
        let p = pipeline(roomy());
        let t = p
            .transform_blocking(
                &png(&DynamicImage::ImageRgba8(source)),
                &options("width=100"),
            )
            .unwrap();
        assert_eq!(t.frame.layout(), Layout::Rgba8);
        assert_eq!((t.frame.width(), t.frame.height()), (100, 50));
        assert_eq!(t.frame.pixel(5, 25), &[255, 255, 255, 255]);
        assert_eq!(t.frame.pixel(95, 25)[3], 0);
        // At the edge, the transparent red does not tint the white.
        let edge = t.frame.pixel(49, 25);
        assert!(edge[3] > 0 && edge[1] >= 250 && edge[2] >= 250, "{edge:?}");
    }

    #[test]
    fn decodes_webp_and_greyscale() {
        let p = pipeline(roomy());
        let rgba = RgbaImage::from_pixel(64, 32, Rgba([10, 20, 30, 128]));
        let mut webp = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut webp)
            .write_image(rgba.as_raw(), 64, 32, image::ExtendedColorType::Rgba8)
            .unwrap();
        let t = p.transform_blocking(&webp, &options("width=32")).unwrap();
        assert_eq!(t.source, SourceFormat::Webp);
        assert_eq!((t.frame.width(), t.frame.height()), (32, 16));
        assert_eq!(t.frame.pixel(16, 8), &[10, 20, 30, 128]);

        let grey =
            DynamicImage::ImageLuma16(image::ImageBuffer::from_pixel(8, 8, image::Luma([0x8080])));
        let t = p
            .transform_blocking(&png(&grey), &options("format=jpeg"))
            .unwrap();
        assert_eq!(t.frame.layout(), Layout::Rgb8);
        assert_eq!(t.frame.pixel(3, 3), &[128, 128, 128]);
    }

    /// `jpeg` with an EXIF APP1 segment giving `orientation`.
    fn with_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
        let mut tiff = b"MM\0\x2a\0\0\0\x08\0\x01".to_vec();
        tiff.extend_from_slice(&[0x01, 0x12, 0, 3, 0, 0, 0, 1]);
        tiff.extend_from_slice(&orientation.to_be_bytes());
        tiff.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        let mut app1 = b"Exif\0\0".to_vec();
        app1.extend_from_slice(&tiff);
        let mut out = jpeg[..2].to_vec();
        out.extend_from_slice(&[0xff, 0xe1]);
        out.extend_from_slice(&(app1.len() as u16 + 2).to_be_bytes());
        out.extend_from_slice(&app1);
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    #[test]
    fn orients_by_exif_after_resizing() {
        let p = pipeline(roomy());
        // Red on the left, blue on the right; orientation 6 turns it a
        // quarter clockwise for display, so red is on top.
        let source = RgbImage::from_fn(400, 200, |x, _| {
            if x < 200 {
                Rgb([255, 0, 0])
            } else {
                Rgb([0, 0, 255])
            }
        });
        let source = with_orientation(&jpeg(&source), 6);
        let t = p
            .transform_blocking(&source, &options("width=100"))
            .unwrap();
        assert_eq!((t.source_width, t.source_height), (200, 400));
        assert_eq!((t.frame.width(), t.frame.height()), (100, 200));
        assert!(near(t.frame.pixel(50, 10), [255, 0, 0]));
        assert!(near(t.frame.pixel(50, 190), [0, 0, 255]));

        // A flip without a rotation keeps the size and mirrors the bands.
        let source = with_orientation(&jpeg(&bands(300, 30)), 2);
        let t = p
            .transform_blocking(&source, &options("format=webp"))
            .unwrap();
        assert_eq!((t.frame.width(), t.frame.height()), (300, 30));
        assert!(near(t.frame.pixel(10, 15), [0, 0, 255]));
        assert!(near(t.frame.pixel(290, 15), [255, 0, 0]));
    }

    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &b in bytes {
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

    /// A PNG whose header says `width` by `height` and whose data is
    /// empty: enough to read its size, not to decode it.
    fn png_header(width: u32, height: u32) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut chunk = |kind: &[u8], data: &[u8]| {
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            let mut body = kind.to_vec();
            body.extend_from_slice(data);
            out.extend_from_slice(&body);
            out.extend_from_slice(&crc32(&body).to_be_bytes());
        };
        let mut ihdr = width.to_be_bytes().to_vec();
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 0]);
        chunk(b"IHDR", &ihdr);
        chunk(b"IDAT", &[]);
        chunk(b"IEND", &[]);
        out
    }

    #[test]
    fn refuses_a_source_over_the_pixel_budget_before_decoding() {
        let p = pipeline(roomy());
        // 60 megapixels, which would take 180 MB to decode.
        let r = p.transform_blocking(&png_header(10_000, 6_000), &options("width=800"));
        assert_eq!(
            r.unwrap_err(),
            Refusal::TooManyPixels {
                width: 10_000,
                height: 6_000,
                max: 50_000_000
            }
        );
        // Exactly at the budget, the header passes and the empty data fails.
        let p = pipeline(Budget {
            max_source_pixels: 6_000,
            ..Budget::default()
        });
        let r = p.transform_blocking(&png_header(100, 60), &options("width=80"));
        assert_eq!(r.unwrap_err().reason(), "malformed");
        let r = p.transform_blocking(&png_header(100, 61), &options("width=80"));
        assert_eq!(r.unwrap_err().reason(), "pixels");
    }

    #[test]
    fn refuses_what_it_cannot_decode() {
        let p = pipeline(roomy());
        let o = options("width=10");
        assert_eq!(
            p.transform_blocking(b"GIF89a....", &o).unwrap_err(),
            Refusal::Unsupported
        );
        assert_eq!(
            p.transform_blocking(b"", &o).unwrap_err(),
            Refusal::Unsupported
        );
        let source = jpeg(&bands(64, 64));
        let r = p.transform_blocking(&source[..20], &o);
        assert!(matches!(r, Err(Refusal::Malformed(_))), "{r:?}");
        // The decoder's memory limit is the budget's RGBA size plus 64 MiB,
        // and a decoder that runs into it is refused as memory.
        let p = pipeline(Budget {
            max_source_pixels: 1,
            ..Budget::default()
        });
        assert_eq!(p.inner.budget.max_alloc(), 4 + (64 << 20));
        assert_eq!(
            refusal(ImageError::Limits(image::error::LimitError::from_kind(
                image::error::LimitErrorKind::InsufficientMemory,
            ))),
            Refusal::Memory
        );
    }

    #[test]
    fn renders_each_format() {
        let p = pipeline(roomy());
        let source = jpeg(&bands(300, 200));
        for (format, magic) in [
            (Format::Jpeg, &b"\xff\xd8"[..]),
            (Format::Webp, &b"RIFF"[..]),
            (Format::Avif, &b"\0\0\0"[..]),
        ] {
            let r = p
                .render_blocking(&source, &options("width=60"), format)
                .unwrap();
            assert_eq!(r.image.format, format);
            assert_eq!((r.image.width, r.image.height), (60, 40));
            assert_eq!(r.image.quality, p.encoder().qualities.of(format));
            assert!(r.image.bytes.starts_with(magic), "{format:?}");
            assert_eq!(r.source, SourceFormat::Jpeg);
            assert_eq!((r.source_width, r.source_height), (300, 200));
            // The clock moves at the scheduler's tick, so a render this
            // small may read as no time at all; it never reads more than
            // a generous bound.
            assert!(r.cpu < Duration::from_secs(10));
        }
        // The request's quality wins over the default, and the bands
        // survive the round trip.
        let r = p
            .render_blocking(&source, &options("width=60&quality=95"), Format::Webp)
            .unwrap();
        assert_eq!(r.image.quality, 95);
        let back = image::load_from_memory(&r.image.bytes).unwrap().to_rgb8();
        assert!(near(&back.get_pixel(5, 20).0, [255, 0, 0]));
        assert!(near(&back.get_pixel(30, 20).0, [0, 255, 0]));
        assert!(near(&back.get_pixel(55, 20).0, [0, 0, 255]));
        // Refusals before the encoder are the transform's.
        assert_eq!(
            p.render_blocking(b"GIF89a", &options("width=60"), Format::Webp)
                .unwrap_err(),
            Refusal::Unsupported
        );
    }

    #[test]
    fn refuses_what_the_encoder_cannot_write() {
        // WebP is at most 16,383 pixels a side.
        let p = Pipeline::with_encoder(
            PoolConfig::default(),
            roomy(),
            Limits {
                max_dimension: 20_000,
                max_output_pixels: 50_000_000,
            },
            EncodeConfig::default(),
        );
        let source = png(&DynamicImage::ImageRgb8(bands(17_000, 1)));
        let r = p.render_blocking(&source, &options("format=webp"), Format::Webp);
        let Err(Refusal::Encode(e)) = r else {
            panic!("{r:?}");
        };
        assert_eq!(e.format, Format::Webp);
        assert!(e.reason.contains("DIMENSION"), "{e}");
    }

    #[test]
    fn the_encoder_counts_against_the_cpu_budget() {
        // An AVIF at the slowest speed costs far more than decoding the
        // small source it is made from. Measured first, then held to a
        // budget halfway between the two.
        let source = jpeg(&bands(96, 96));
        let opts = options("format=avif");
        let slow = EncodeConfig {
            avif_speed: 1,
            ..EncodeConfig::default()
        };
        let roomy_pipeline =
            Pipeline::with_encoder(PoolConfig::default(), roomy(), Limits::default(), slow);
        assert_eq!(roomy_pipeline.encoder().avif_speed, 1);
        let decode = roomy_pipeline
            .transform_blocking(&source, &opts)
            .unwrap()
            .cpu;
        let whole = roomy_pipeline
            .render_blocking(&source, &opts, Format::Avif)
            .unwrap()
            .cpu;
        // Several scheduler ticks apart, or the clock cannot tell them.
        assert!(
            whole > decode + Duration::from_millis(20),
            "{decode:?} {whole:?}"
        );
        let p = Pipeline::with_encoder(
            PoolConfig::default(),
            Budget {
                cpu: decode + (whole - decode) / 2,
                ..Budget::default()
            },
            Limits::default(),
            slow,
        );
        let mut refused_at_encode = false;
        for _ in 0..5 {
            if let Err(Refusal::CpuBudget {
                stage: Stage::Encode,
                ..
            }) = p.render_blocking(&source, &opts, Format::Avif)
            {
                refused_at_encode = true;
                break;
            }
        }
        assert!(refused_at_encode);
    }

    #[test]
    fn builds_frames_only_of_whole_buffers() {
        let f = Frame::new(2, 1, Layout::Rgb8, vec![1, 2, 3, 4, 5, 6]).unwrap();
        assert_eq!(f.pixel(1, 0), &[4, 5, 6]);
        assert_eq!(Frame::new(2, 1, Layout::Rgba8, vec![0; 6]), None);
        assert_eq!(Frame::new(0, 1, Layout::Rgb8, vec![]), None);
        assert_eq!(Frame::new(u32::MAX, u32::MAX, Layout::Rgba8, vec![]), None);
    }

    #[test]
    fn refuses_a_transform_over_its_cpu_budget() {
        let p = pipeline(Budget {
            cpu: Duration::from_nanos(1),
            ..Budget::default()
        });
        // The clock moves at the scheduler's tick, so the source takes
        // several ticks to decode, even with the decoder optimised, and the
        // check is retried in case the decode still lands inside one.
        let source = jpeg(&bands(2048, 2048));
        let mut refused_at_decode = false;
        for _ in 0..5 {
            let r = p.transform_blocking(&source, &options("width=100"));
            let Err(Refusal::CpuBudget {
                stage,
                spent,
                budget,
            }) = r
            else {
                panic!("{r:?}");
            };
            assert!(spent > budget);
            if stage == Stage::Decode {
                refused_at_decode = true;
                break;
            }
        }
        assert!(refused_at_decode);

        // A budget a small source's decode fits in and enlarging it to
        // 2,000 x 2,000 does not. The clock is read at the scheduler's
        // tick, so the budget allows a few ticks for the decode and the
        // check is retried in case one lands badly.
        let source = png(&DynamicImage::ImageRgb8(bands(48, 48)));
        let p = pipeline(Budget {
            cpu: Duration::from_millis(12),
            ..Budget::default()
        });
        let mut refused_at_resize = false;
        for _ in 0..5 {
            if let Err(Refusal::CpuBudget {
                stage: Stage::Resize,
                ..
            }) = p.transform_blocking(&source, &options("width=2000&fit=contain"))
            {
                refused_at_resize = true;
                break;
            }
        }
        assert!(refused_at_resize);
    }

    #[test]
    fn the_cpu_clock_counts_this_threads_work() {
        assert_eq!(
            parse_schedstat("12345 6 7\n"),
            Some(Duration::from_nanos(12345))
        );
        assert_eq!(parse_schedstat(""), None);
        assert_eq!(parse_schedstat("x 1 2"), None);
        let clock = CpuClock::start();
        let mut x = 0u64;
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(30) {
            x = std::hint::black_box(x.wrapping_mul(31).wrapping_add(7));
        }
        let spent = clock.spent();
        assert!(spent >= Duration::from_millis(5), "{spent:?}");
        assert!(
            spent <= clock.wall.elapsed() + Duration::from_millis(10),
            "{spent:?}"
        );
        // Sleeping uses no CPU, where the thread's CPU time can be read.
        if thread_cpu_time().is_some() {
            let before = clock.spent();
            std::thread::sleep(Duration::from_millis(50));
            assert!(clock.spent() - before < Duration::from_millis(25));
        }
    }

    #[test]
    fn refusals_name_their_reason() {
        let all = [
            Refusal::Busy,
            Refusal::Unsupported,
            Refusal::TooManyPixels {
                width: 1,
                height: 2,
                max: 1,
            },
            Refusal::Memory,
            Refusal::Malformed("bad".into()),
            Refusal::CpuBudget {
                stage: Stage::Resize,
                spent: Duration::from_millis(250),
                budget: Duration::from_millis(200),
            },
            Refusal::Encode(EncodeError {
                format: Format::Webp,
                reason: "bad dimension".into(),
            }),
            Refusal::Failed,
        ];
        let reasons: Vec<_> = all.iter().map(Refusal::reason).collect();
        assert_eq!(
            reasons,
            [
                "busy",
                "unsupported",
                "pixels",
                "memory",
                "malformed",
                "cpu",
                "encode",
                "failed"
            ]
        );
        assert_eq!(all[6].to_string(), "the webp encoder failed: bad dimension");
        assert_eq!(Stage::Encode.as_str(), "encode");
        for r in &all {
            assert!(!r.to_string().is_empty());
        }
        assert_eq!(
            all[5].to_string(),
            "the transform used 250000 us of CPU by the end of resize, over its budget of 200000 us"
        );
        assert_eq!(
            all[2].to_string(),
            "the source is 1x2, over the budget of 1 pixels"
        );
        assert_eq!(SourceFormat::Webp.as_str(), "webp");
        assert_eq!(Stage::Decode.as_str(), "decode");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn transforms_on_the_pool() {
        let p = Pipeline::new(
            PoolConfig {
                workers: 2,
                queue: 6,
            },
            roomy(),
            Limits::default(),
        );
        assert!(format!("{p:?}").contains("capacity: 8"));
        let source = Bytes::from(jpeg(&bands(300, 200)));
        let jobs: Vec<_> = (0..8)
            .map(|i| {
                let p = p.clone();
                let source = source.clone();
                tokio::spawn(async move {
                    p.transform(source, options(&format!("width={}", 50 + i)))
                        .await
                })
            })
            .collect();
        for (i, job) in jobs.into_iter().enumerate() {
            let t = job.await.unwrap().unwrap();
            assert_eq!(t.frame.width(), 50 + i as u32);
        }
        let r = p
            .render(source, options("width=40"), Format::Webp)
            .await
            .unwrap();
        assert_eq!((r.image.format, r.image.width), (Format::Webp, 40));
        assert_eq!(p.in_flight(), 0);
        assert_eq!(p.budget(), &roomy());
        assert_eq!(p.limits(), &Limits::default());
    }

    #[tokio::test]
    async fn refuses_when_full_and_frees_a_dropped_place() {
        let p = Pipeline::new(
            PoolConfig {
                workers: 1,
                queue: 1,
            },
            roomy(),
            Limits::default(),
        );
        let source = Bytes::from(jpeg(&bands(30, 20)));
        // Hold the one worker, so a transform waits in the queue.
        let worker = p.inner.workers.clone().acquire_owned().await.unwrap();
        let mut waiting = Box::pin(p.transform(source.clone(), options("width=10")));
        let mut cx = Context::from_waker(Waker::noop());
        assert!(waiting.as_mut().poll(&mut cx).is_pending());
        assert_eq!(p.in_flight(), 1);
        // A place held by someone else fills the queue.
        let other = p.admit().unwrap();
        assert!(p.admit().is_none());
        assert_eq!(
            p.transform(source.clone(), options("width=10"))
                .await
                .unwrap_err(),
            Refusal::Busy
        );
        drop(other);
        // Giving up while queued gives the place back.
        drop(waiting);
        assert_eq!(p.in_flight(), 0);
        drop(worker);
        let t = p.transform(source, options("width=10")).await.unwrap();
        assert_eq!((t.frame.width(), t.frame.height()), (10, 7));
        assert_eq!(p.in_flight(), 0);
    }

    #[test]
    fn frames_debug_without_their_pixels() {
        let f = Frame {
            width: 2,
            height: 1,
            layout: Layout::Rgba8,
            pixels: vec![0; 8],
        };
        assert_eq!(
            format!("{f:?}"),
            "Frame { width: 2, height: 1, layout: Rgba8, bytes: 8 }"
        );
        assert_eq!(Layout::Rgb8.bytes_per_pixel(), 3);
        assert!(PoolConfig::default().workers >= 1);
    }
}
