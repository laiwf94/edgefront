//! The image pipeline on one core: its decode and resize stages through
//! [`Pipeline::transform_blocking`], and whole transforms, encoder
//! included, through [`Pipeline::render_blocking`].
//!
//! The source is a 1,920 x 1,080 (2.07 megapixel) photo-like JPEG at
//! quality 85: smooth gradients under a fine deterministic texture, so the
//! decoder sees realistic coefficients rather than flat blocks.
//!
//! - `decode`: decoded at its own size, no resize;
//! - `to_1024`: decoded and resized to 1,024 pixels wide (Lanczos3), the
//!   size the week's p99 target is set at;
//! - `cover_400`: decoded, cropped and resized to a 400 x 400 thumbnail;
//! - `png_rgba_to_1024`: the same picture as an RGBA PNG with an alpha
//!   gradient, decoded and resized with premultiplied alpha;
//! - `render/webp_1024`, `render/jpeg_1024`: the JPEG decoded, resized to
//!   1,024 pixels wide and encoded at the format's default quality, the
//!   whole transform the week's 40 ms p99 target is for (`webp_1024`);
//! - `render/avif_800`: the same to 800 pixels wide as AVIF, the costliest
//!   encoder, at its default speed.

use std::hint::black_box;
use std::io::Cursor;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use edgefront_cache::media::image::options::{Format, ImageOptions, Limits};
use edgefront_cache::media::image::pipeline::{Budget, Pipeline, PoolConfig};
use http::HeaderMap;
use image::{DynamicImage, ImageEncoder, ImageFormat, Rgb, RgbImage};

const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;

fn photo() -> RgbImage {
    RgbImage::from_fn(WIDTH, HEIGHT, |x, y| {
        // A cheap hash of the position for texture.
        let h = (x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77)).rotate_left(13);
        let noise = (h >> 24) as i32 % 24 - 12;
        let r = (x * 255 / WIDTH) as i32 + noise;
        let g = (y * 255 / HEIGHT) as i32 + noise;
        let b = (((x + y) / 8) % 256) as i32 - noise;
        Rgb([r, g, b].map(|c| c.clamp(0, 255) as u8))
    })
}

fn options(query: &str) -> ImageOptions {
    ImageOptions::parse(query, &HeaderMap::new(), &Limits::default())
        .unwrap()
        .unwrap()
}

fn bench(c: &mut Criterion) {
    let photo = photo();
    let mut jpeg = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 85)
        .write_image(
            photo.as_raw(),
            WIDTH,
            HEIGHT,
            image::ExtendedColorType::Rgb8,
        )
        .unwrap();
    let mut rgba = DynamicImage::ImageRgb8(photo).into_rgba8();
    for (x, _, p) in rgba.enumerate_pixels_mut() {
        p.0[3] = (x * 255 / WIDTH) as u8;
    }
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(rgba)
        .write_to(&mut png, ImageFormat::Png)
        .unwrap();
    let png = png.into_inner();

    let pipeline = Pipeline::new(
        PoolConfig {
            workers: 1,
            queue: 0,
        },
        Budget {
            cpu: std::time::Duration::from_secs(10),
            ..Budget::default()
        },
        Limits::default(),
    );
    let mut group = c.benchmark_group("image_pipeline");
    group.throughput(Throughput::Elements(1));
    group.sample_size(50);
    for (name, source, query) in [
        ("decode", &jpeg, "format=webp"),
        ("to_1024", &jpeg, "width=1024&format=webp"),
        (
            "cover_400",
            &jpeg,
            "width=400&height=400&fit=cover&format=webp",
        ),
        ("png_rgba_to_1024", &png, "width=1024&format=webp"),
    ] {
        let options = options(query);
        group.bench_function(name, |b| {
            b.iter(|| {
                pipeline
                    .transform_blocking(black_box(source), &options)
                    .unwrap()
            })
        });
    }
    group.finish();

    let mut group = c.benchmark_group("image_pipeline/render");
    group.throughput(Throughput::Elements(1));
    group.sample_size(30);
    for (name, query, format) in [
        ("webp_1024", "width=1024", Format::Webp),
        ("jpeg_1024", "width=1024", Format::Jpeg),
        ("avif_800", "width=800", Format::Avif),
    ] {
        let options = options(query);
        group.bench_function(name, |b| {
            b.iter(|| {
                pipeline
                    .render_blocking(black_box(&jpeg), &options, format)
                    .unwrap()
            })
        });
    }
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
