//! Timing probe for the app's own picture paths (NOT part of the app;
//! `docs/performance/binary-size.md`, *What `"z"` cost a picture*).
//!
//! `perf_probe` times the render path and none of this: a picture fitted into
//! the cells it is drawn in (`images::store::load_fitted` — what drawing a
//! paste does the first time, on the UI loop) and a picture downscaled for the
//! model (`images::payload::downscale_file_to` — once per picture, on the
//! turn's thread). This probe times both on pictures it writes itself: a
//! 1920x1080 screenshot as a PNG, a JPEG and a WebP, and a 640x400 GIF of it,
//! each fitted into a 120x35-cell box of 10x20-pixel cells; and a 3000x2000
//! photo as a PNG and a JPEG, each downscaled to 2000 pixels. Seven rounds of
//! each, the median.
//!
//! Run:  cargo run --profile dist --example picture_paths_probe [DIR]
//!
//! `DIR` keeps the pictures between runs, written by the first and read by
//! every run after it, so two builds are timed on the same files; without it
//! they are written to a fresh temporary directory.

use std::path::{Path, PathBuf};
use std::time::Instant;

use image::ImageFormat;

const ROUNDS: usize = 7;

/// The cell box the screenshots are fitted into, in pixels: 120x35 cells of
/// 10x20.
const CELL_BOX: (u32, u32) = (1200, 700);

fn main() {
    let kept = std::env::args().nth(1).map(PathBuf::from);
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = kept.unwrap_or_else(|| temp.path().to_path_buf());
    if !dir.join("big.jpg").exists() {
        write_pictures(&dir);
    }
    for (name, label) in [
        ("shot.png", "fitted PNG"),
        ("shot.jpg", "fitted JPEG"),
        ("shot.webp", "fitted WebP"),
        ("small.gif", "fitted GIF"),
    ] {
        let path = dir.join(name).to_string_lossy().into_owned();
        report(
            label,
            median_ms(|| alter_zero::images::load_fitted(&path, CELL_BOX).is_some()),
        );
    }
    for (name, format, label) in [
        ("big.png", ImageFormat::Png, "downscaled PNG"),
        ("big.jpg", ImageFormat::Jpeg, "downscaled JPEG"),
    ] {
        let path = dir.join(name);
        report(
            label,
            median_ms(|| alter_zero::images::downscale_file_to(&path, format, 2000).is_some()),
        );
    }
}

/// The pictures every run times: a screenshot (a dark sidebar, a light page
/// of text-like strokes, a gradient band) and a photo (smooth gradients under
/// fine noise).
fn write_pictures(dir: &Path) {
    std::fs::create_dir_all(dir).expect("the picture directory");
    let shot = image::RgbImage::from_fn(1920, 1080, |x, y| {
        if y > 900 {
            let g = u8::try_from(x * 255 / 1920).unwrap_or(u8::MAX);
            return image::Rgb([g, 128, 255 - g]);
        }
        let row = y / 18;
        let in_line = (y % 18) > 3 && (y % 18) < 14 && row % 3 != 2;
        let cell = (x / 7)
            .wrapping_mul(2_654_435_761)
            .wrapping_add(row.wrapping_mul(40_503));
        if in_line && cell % 5 != 0 && x % 7 < 5 && x > 320 && x < 1800 {
            image::Rgb([20, 20, 24])
        } else if x < 300 {
            image::Rgb([30, 30, 36])
        } else {
            image::Rgb([250, 250, 250])
        }
    });
    for name in ["shot.png", "shot.jpg", "shot.webp"] {
        shot.save(dir.join(name)).expect("the screenshot");
    }
    image::imageops::thumbnail(&shot, 640, 400)
        .save(dir.join("small.gif"))
        .expect("the GIF");
    let photo = image::RgbImage::from_fn(3000, 2000, |x, y| {
        let noise =
            (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)).wrapping_mul(2_654_435_761) >> 27;
        let noise = u8::try_from(noise).unwrap_or(0);
        let channel = |v: u32, of: u32| u8::try_from(v * 223 / of).unwrap_or(u8::MAX);
        image::Rgb([
            channel(x, 3000).saturating_add(noise),
            channel(y, 2000).saturating_add(noise),
            channel(x + y, 5000),
        ])
    });
    for name in ["big.png", "big.jpg"] {
        photo.save(dir.join(name)).expect("the photo");
    }
}

/// The median of [`ROUNDS`] timings of `work`, and whether every round
/// produced a picture.
fn median_ms(mut work: impl FnMut() -> bool) -> (f64, bool) {
    let mut times = Vec::with_capacity(ROUNDS);
    let mut produced = true;
    for _ in 0..ROUNDS {
        let start = Instant::now();
        produced &= work();
        times.push(start.elapsed().as_secs_f64() * 1e3);
    }
    times.sort_by(f64::total_cmp);
    (times[times.len() / 2], produced)
}

fn report(label: &str, (ms, produced): (f64, bool)) {
    let failed = if produced { "" } else { "  (no picture)" };
    println!("{label:<16} {ms:8.2} ms{failed}");
}
