//! Counters for the image pipeline: transforms made by output format, the
//! bytes they saved against their sources, the CPU time each took, and the
//! transforms refused by reason.
//!
//! [`ImageMetrics`] is a fixed set of relaxed atomics, like the server's
//! other families, so recording a transform costs a few uncontended adds.
//! The caller records each outcome of [`Pipeline::render`] with
//! [`ImageMetrics::record`], and the server writes the families into its
//! `/metrics` exposition with [`ImageMetrics::render`].
//!
//! The counters compile without the `images` feature, so a server can
//! expose the families whether or not its build transforms images; only
//! the methods that take the pipeline's results need it.
//!
//! [`Pipeline::render`]: super::pipeline::Pipeline::render

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use edgefront_core::metrics::{Histogram, Kind, counter, family};

use super::options::Format;
#[cfg(feature = "images")]
use super::pipeline::{Refusal, Rendered};

/// Every reason a transform is refused, as [`Refusal::reason`] names it,
/// in the order the refusals family lists them.
///
/// [`Refusal::reason`]: super::pipeline::Refusal::reason
pub const REASONS: [&str; 8] = [
    "busy",
    "unsupported",
    "pixels",
    "memory",
    "malformed",
    "cpu",
    "encode",
    "failed",
];

/// The image pipeline's metric families.
#[derive(Debug, Default)]
pub struct ImageMetrics {
    /// Transforms made, by output format, in [`Format::ALL`]'s order.
    transforms: [AtomicU64; Format::ALL.len()],
    /// Bytes of the sources the transforms were made from.
    source_bytes: AtomicU64,
    /// Bytes of the transforms' output.
    output_bytes: AtomicU64,
    /// Bytes saved: the sum over transforms of how much smaller the output
    /// is than its source, nothing for one that came out larger.
    saved_bytes: AtomicU64,
    /// Transforms whose output is larger than their source.
    larger: AtomicU64,
    /// The thread CPU time of each transform made: decode, resize, orient
    /// and encode.
    cpu: Histogram,
    /// Transforms refused, by reason, in [`REASONS`]' order.
    refused: [AtomicU64; REASONS.len()],
}

impl ImageMetrics {
    /// Records a transform made from `source_len` bytes into `output_len`
    /// bytes of `format`, using `cpu` of thread CPU time.
    pub fn transformed(&self, format: Format, source_len: usize, output_len: usize, cpu: Duration) {
        let i = Format::ALL
            .iter()
            .position(|f| *f == format)
            .expect("every format is listed");
        self.transforms[i].fetch_add(1, Ordering::Relaxed);
        let (source, output) = (len(source_len), len(output_len));
        self.source_bytes.fetch_add(source, Ordering::Relaxed);
        self.output_bytes.fetch_add(output, Ordering::Relaxed);
        if output > source {
            self.larger.fetch_add(1, Ordering::Relaxed);
        } else {
            self.saved_bytes
                .fetch_add(source - output, Ordering::Relaxed);
        }
        self.cpu.observe(cpu);
    }

    /// Records a refused transform by its reason, one of [`REASONS`].
    ///
    /// # Panics
    ///
    /// On a reason not in [`REASONS`]: the list and the refusals are kept
    /// in step by a test, so this is a bug in the caller.
    pub fn refused_for(&self, reason: &str) {
        let i = REASONS
            .iter()
            .position(|r| *r == reason)
            .unwrap_or_else(|| panic!("unknown refusal reason {reason:?}"));
        self.refused[i].fetch_add(1, Ordering::Relaxed);
    }

    /// Records a refused transform.
    #[cfg(feature = "images")]
    pub fn refused(&self, refusal: &Refusal) {
        self.refused_for(refusal.reason());
    }

    /// Records what [`Pipeline::render`] made of a source of `source_len`
    /// bytes: the transform, or why it was refused.
    ///
    /// [`Pipeline::render`]: super::pipeline::Pipeline::render
    #[cfg(feature = "images")]
    pub fn record(&self, source_len: usize, result: &Result<Rendered, Refusal>) {
        match result {
            Ok(r) => self.transformed(r.image.format, source_len, r.image.bytes.len(), r.cpu),
            Err(refusal) => self.refused(refusal),
        }
    }

    /// Transforms made into `format`.
    pub fn transforms(&self, format: Format) -> u64 {
        let i = Format::ALL
            .iter()
            .position(|f| *f == format)
            .expect("every format is listed");
        get(&self.transforms[i])
    }

    /// Transforms made into any format.
    pub fn transforms_total(&self) -> u64 {
        self.transforms.iter().map(get).sum()
    }

    /// Transforms refused for `reason`; 0 for a reason not in [`REASONS`].
    pub fn refusals(&self, reason: &str) -> u64 {
        REASONS
            .iter()
            .position(|r| *r == reason)
            .map_or(0, |i| get(&self.refused[i]))
    }

    /// Bytes of the sources the transforms were made from.
    pub fn source_bytes(&self) -> u64 {
        get(&self.source_bytes)
    }

    /// Bytes of the transforms' output.
    pub fn output_bytes(&self) -> u64 {
        get(&self.output_bytes)
    }

    /// Bytes the transforms saved against their sources.
    pub fn saved_bytes(&self) -> u64 {
        get(&self.saved_bytes)
    }

    /// Transforms whose output came out larger than their source.
    pub fn larger(&self) -> u64 {
        get(&self.larger)
    }

    /// Writes every family in the text exposition format, each name
    /// starting `<prefix>_image_`.
    pub fn render(&self, out: &mut String, prefix: &str) {
        let name = format!("{prefix}_image_transforms_total");
        family(
            out,
            &name,
            "Images transformed, by output format.",
            Kind::Counter,
        );
        for (f, n) in Format::ALL.iter().zip(&self.transforms) {
            let _ = writeln!(out, "{name}{{format=\"{}\"}} {}", f.as_str(), get(n));
        }
        counter(
            out,
            &format!("{prefix}_image_source_bytes_total"),
            "Bytes of the sources images were transformed from.",
            self.source_bytes(),
        );
        counter(
            out,
            &format!("{prefix}_image_output_bytes_total"),
            "Bytes of transformed images.",
            self.output_bytes(),
        );
        counter(
            out,
            &format!("{prefix}_image_saved_bytes_total"),
            "Bytes transformed images saved against their sources; nothing for one that came out larger.",
            self.saved_bytes(),
        );
        counter(
            out,
            &format!("{prefix}_image_larger_total"),
            "Transformed images larger than their source.",
            self.larger(),
        );
        let name = format!("{prefix}_image_transform_cpu_seconds");
        family(
            out,
            &name,
            "Thread CPU time of each image transformed: decode, resize and encode.",
            Kind::Histogram,
        );
        self.cpu.render(out, &name);
        let name = format!("{prefix}_image_refused_total");
        family(
            out,
            &name,
            "Image transforms refused, by reason; each was served the original.",
            Kind::Counter,
        );
        for (r, n) in REASONS.iter().zip(&self.refused) {
            let _ = writeln!(out, "{name}{{reason=\"{r}\"}} {}", get(n));
        }
    }
}

fn get(a: &AtomicU64) -> u64 {
    a.load(Ordering::Relaxed)
}

fn len(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The value of the one sample `series` in `text`.
    fn sample(text: &str, series: &str) -> u64 {
        let prefix = format!("{series} ");
        let line = text
            .lines()
            .find(|l| l.starts_with(&prefix))
            .unwrap_or_else(|| panic!("no {series} in\n{text}"));
        line[prefix.len()..].parse().unwrap()
    }

    #[test]
    fn counts_transforms_and_the_bytes_they_save() {
        let m = ImageMetrics::default();
        m.transformed(Format::Webp, 10_000, 4_000, Duration::from_millis(30));
        m.transformed(Format::Webp, 5_000, 1_000, Duration::from_millis(12));
        m.transformed(Format::Avif, 10_000, 2_500, Duration::from_millis(140));
        // A tiny source re-encoded larger saves nothing.
        m.transformed(Format::Jpeg, 300, 700, Duration::from_micros(800));
        assert_eq!(m.transforms(Format::Webp), 2);
        assert_eq!(m.transforms(Format::Avif), 1);
        assert_eq!(m.transforms(Format::Jpeg), 1);
        assert_eq!(m.transforms_total(), 4);
        assert_eq!(m.source_bytes(), 25_300);
        assert_eq!(m.output_bytes(), 8_200);
        assert_eq!(m.saved_bytes(), 6_000 + 4_000 + 7_500);
        assert_eq!(m.larger(), 1);
        assert_eq!(m.cpu.count(), 4);
        assert_eq!(m.refusals("cpu"), 0);
    }

    #[test]
    fn counts_refusals_by_reason() {
        let m = ImageMetrics::default();
        for r in REASONS {
            m.refused_for(r);
        }
        m.refused_for("cpu");
        m.refused_for("pixels");
        m.refused_for("pixels");
        assert_eq!(m.refusals("busy"), 1);
        assert_eq!(m.refusals("cpu"), 2);
        assert_eq!(m.refusals("pixels"), 3);
        assert_eq!(m.refusals("not a reason"), 0);
        assert_eq!(m.transforms_total(), 0);
        assert_eq!(m.cpu.count(), 0);
    }

    #[test]
    #[should_panic(expected = "unknown refusal reason \"tired\"")]
    fn an_unknown_reason_is_a_bug() {
        ImageMetrics::default().refused_for("tired");
    }

    #[test]
    fn every_rendered_line_parses() {
        let m = ImageMetrics::default();
        m.transformed(Format::Webp, 10_000, 4_000, Duration::from_millis(30));
        m.transformed(Format::Avif, 9_000, 2_000, Duration::from_millis(140));
        m.transformed(Format::Jpeg, 100, 300, Duration::from_millis(2));
        m.refused_for("cpu");
        m.refused_for("busy");
        m.refused_for("busy");
        let mut text = String::new();
        m.render(&mut text, "cachet");

        let mut families = Vec::new();
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("# TYPE ") {
                families.push(rest.to_owned());
                continue;
            }
            if line.starts_with('#') {
                assert!(line.starts_with("# HELP cachet_image_"), "{line}");
                continue;
            }
            let (series, value) = line.rsplit_once(' ').unwrap();
            assert!(series.starts_with("cachet_image_"), "{line}");
            assert!(value.parse::<f64>().is_ok(), "{line}");
        }
        assert_eq!(
            families,
            [
                "cachet_image_transforms_total counter",
                "cachet_image_source_bytes_total counter",
                "cachet_image_output_bytes_total counter",
                "cachet_image_saved_bytes_total counter",
                "cachet_image_larger_total counter",
                "cachet_image_transform_cpu_seconds histogram",
                "cachet_image_refused_total counter",
            ]
        );

        assert_eq!(
            sample(&text, "cachet_image_transforms_total{format=\"avif\"}"),
            1
        );
        assert_eq!(
            sample(&text, "cachet_image_transforms_total{format=\"webp\"}"),
            1
        );
        assert_eq!(
            sample(&text, "cachet_image_transforms_total{format=\"jpeg\"}"),
            1
        );
        assert_eq!(sample(&text, "cachet_image_source_bytes_total"), 19_100);
        assert_eq!(sample(&text, "cachet_image_output_bytes_total"), 6_300);
        assert_eq!(sample(&text, "cachet_image_saved_bytes_total"), 13_000);
        assert_eq!(sample(&text, "cachet_image_larger_total"), 1);
        // 2 ms and 30 ms fall at or under 0.05 s; 140 ms only under 0.25 s.
        assert_eq!(
            sample(
                &text,
                "cachet_image_transform_cpu_seconds_bucket{le=\"0.05\"}"
            ),
            2
        );
        assert_eq!(
            sample(
                &text,
                "cachet_image_transform_cpu_seconds_bucket{le=\"0.25\"}"
            ),
            3
        );
        assert_eq!(sample(&text, "cachet_image_transform_cpu_seconds_count"), 3);
        assert!(text.contains("cachet_image_transform_cpu_seconds_sum 0.172\n"));
        for r in REASONS {
            let want = match r {
                "busy" => 2,
                "cpu" => 1,
                _ => 0,
            };
            assert_eq!(
                sample(
                    &text,
                    &format!("cachet_image_refused_total{{reason=\"{r}\"}}")
                ),
                want,
                "{r}"
            );
        }
    }

    #[cfg(feature = "images")]
    mod with_the_pipeline {
        use super::super::*;
        use crate::media::image::encode::EncodeError;
        use crate::media::image::options::{ImageOptions, Limits};
        use crate::media::image::pipeline::{Budget, Pipeline, PoolConfig, Stage};
        use bytes::Bytes;
        use http::HeaderMap;
        use image::{ImageEncoder, Rgb, RgbImage};

        /// Every refusal the pipeline can give, one of each.
        fn every_refusal() -> Vec<Refusal> {
            vec![
                Refusal::Busy,
                Refusal::Unsupported,
                Refusal::TooManyPixels {
                    width: 10_000,
                    height: 10_000,
                    max: 50_000_000,
                },
                Refusal::Memory,
                Refusal::Malformed("truncated".into()),
                Refusal::CpuBudget {
                    stage: Stage::Decode,
                    spent: Duration::from_millis(250),
                    budget: Duration::from_millis(200),
                },
                Refusal::Encode(EncodeError {
                    format: Format::Webp,
                    reason: "too wide".into(),
                }),
                Refusal::Failed,
            ]
        }

        #[test]
        fn every_refusal_has_its_own_reason() {
            let m = ImageMetrics::default();
            let refusals = every_refusal();
            assert_eq!(refusals.len(), REASONS.len());
            for r in &refusals {
                m.refused(r);
            }
            for reason in REASONS {
                assert_eq!(m.refusals(reason), 1, "{reason}");
            }
        }

        fn jpeg(width: u32, height: u32) -> Vec<u8> {
            // A gradient with some texture, so the encoders have work.
            let image = RgbImage::from_fn(width, height, |x, y| {
                Rgb([
                    (x * 255 / width) as u8,
                    (y * 255 / height) as u8,
                    ((x ^ y) & 0xff) as u8,
                ])
            });
            let mut out = Vec::new();
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 95)
                .write_image(
                    image.as_raw(),
                    width,
                    height,
                    image::ExtendedColorType::Rgb8,
                )
                .unwrap();
            out
        }

        #[tokio::test]
        async fn records_what_the_pipeline_renders_and_refuses() {
            let pipeline = Pipeline::new(
                PoolConfig {
                    workers: 1,
                    queue: 1,
                },
                Budget {
                    // Room for debug, coverage and ThreadSanitizer builds.
                    cpu: Duration::from_secs(60),
                    ..Budget::default()
                },
                Limits::default(),
            );
            let options = ImageOptions::parse("width=64", &HeaderMap::new(), &Limits::default())
                .unwrap()
                .unwrap();
            let m = ImageMetrics::default();

            let source = Bytes::from(jpeg(256, 192));
            let made = pipeline
                .render(source.clone(), options.clone(), Format::Webp)
                .await;
            m.record(source.len(), &made);
            let made = made.unwrap();
            assert_eq!(made.image.width, 64);

            let junk = Bytes::from_static(b"not an image at all");
            let refused = pipeline
                .render(junk.clone(), options.clone(), Format::Webp)
                .await;
            m.record(junk.len(), &refused);
            assert_eq!(refused.unwrap_err(), Refusal::Unsupported);

            assert_eq!(m.transforms(Format::Webp), 1);
            assert_eq!(m.transforms_total(), 1);
            assert_eq!(m.source_bytes(), source.len() as u64);
            assert_eq!(m.output_bytes(), made.image.bytes.len() as u64);
            assert!(made.image.bytes.len() < source.len());
            assert_eq!(
                m.saved_bytes(),
                (source.len() - made.image.bytes.len()) as u64
            );
            assert_eq!(m.larger(), 0);
            assert_eq!(m.cpu.count(), 1);
            assert_eq!(m.refusals("unsupported"), 1);
            let mut text = String::new();
            m.render(&mut text, "cachet");
            assert!(text.contains("cachet_image_transform_cpu_seconds_count 1\n"));
            assert!(text.contains("cachet_image_refused_total{reason=\"unsupported\"} 1\n"));
        }
    }
}
