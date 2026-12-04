//! An image `read` must not read a file whole that it can send none of
//! (`docs/tools/tools.md`, `docs/performance/memory.md`).
//!
//! The image branch of `read` read the whole file before looking at it. Past
//! the downscale's source cap (64 MiB) the picture can be neither shrunk nor
//! sent as it is — only a copy an earlier turn shrank can go — so the answer
//! is the header's facts and a refusal, and the read was all cost: a disk
//! image named `.png` was gigabytes read into the turn's thread to say it
//! was too large. Such a file is answered from its header now.
//!
//! An integration test for the reason `model_parse_memory.rs` is one: the
//! reading is process-wide, and a lone `#[test]` in its own binary has
//! nothing running beside it to pollute it. It skips where `/proc` (or the
//! peak reset, Linux 4.0+) is absent.

use std::io::Write;
use std::path::Path;

use alter_zero::llm::exec::{RealToolExecutor, ToolExecutor};
use alter_zero::llm::tools::{READ_IMAGE_MAX_BYTES, ToolCallRequest, ToolOutcome};
use alter_zero::stream::CancelToken;

/// A `/proc/self/status` field in KiB.
fn status_kib(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let value = status.lines().find_map(|l| l.strip_prefix(field))?;
    value
        .trim_start_matches(':')
        .trim()
        .trim_end_matches(" kB")
        .trim()
        .parse()
        .ok()
}

/// Set the peak (`VmHWM`) back to what is resident now.
fn reset_peak() -> bool {
    std::fs::write("/proc/self/clear_refs", "5").is_ok()
}

/// The model's `read` of `path`.
fn read(path: &Path) -> ToolOutcome {
    let call = ToolCallRequest {
        id: "gate".to_string(),
        name: "read".to_string(),
        arguments: serde_json::json!({ "file_path": path }).to_string(),
    };
    RealToolExecutor::new().execute(&call, &CancelToken::new(), &mut |_| {})
}

/// Read `encoded` with 128 MiB after it, written a megabyte at a time —
/// past the downscale's reach, so too large to attach — and check the
/// answer and what reading it raised the peak by.
fn answers_from_its_header(dir: &Path, name: &str, encoded: &[u8]) {
    let path = dir.join(name);
    {
        let mut file = std::io::BufWriter::new(std::fs::File::create(&path).expect("create"));
        file.write_all(encoded).expect("write");
        let zeros = vec![0u8; 1 << 20];
        for _ in 0..128 {
            file.write_all(&zeros).expect("write");
        }
        file.flush().expect("flush");
    }
    let size = std::fs::metadata(&path).expect("stat").len();

    let before = status_kib("VmRSS").expect("rss");
    assert!(reset_peak());
    let out = read(&path);
    let peak = status_kib("VmHWM").expect("hwm").saturating_sub(before);
    eprintln!("reading a {size}-byte {name} raised the peak by {peak} KiB");

    const MB: f64 = 1024.0 * 1024.0;
    assert!(!out.ok, "{}", out.output);
    assert_eq!(
        out.output,
        format!(
            "image {} is too large to attach ({:.1} MB; the limit is {:.2} MB) — turn on \
             Auto-resize images in /settings, or downscale it with a bash command first",
            path.display(),
            size as f64 / MB,
            READ_IMAGE_MAX_BYTES as f64 / MB,
        ),
        "the answer a read of the whole file gave"
    );
    assert!(
        peak < 16 * 1024,
        "reading a {size}-byte {name} raised the peak resident set by {peak} KiB"
    );
    std::fs::remove_file(&path).expect("remove");
}

#[test]
fn an_image_too_large_to_shrink_is_answered_from_its_header() {
    if status_kib("VmRSS").is_none() || !reset_peak() {
        eprintln!("no /proc peak reset — skipping the resident-memory probe");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let encode = |width, height, format| {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_pixel(width, height, image::Rgb([10, 120, 220]))
            .write_to(&mut out, format)
            .expect("encode");
        out.into_inner()
    };

    // Warm the path, so the reading below is the file's cost and not
    // first-touch page faults.
    let warm = dir.path().join("warm.png");
    std::fs::write(&warm, encode(4, 4, image::ImageFormat::Png)).expect("write");
    assert!(read(&warm).ok);

    // A 3000 by 2000 picture in each format whose header the image decoder
    // reads without the rest — and a JPEG, whose decoder reads the whole
    // file before it looks at the header.
    answers_from_its_header(
        dir.path(),
        "picture.png",
        &encode(3000, 2000, image::ImageFormat::Png),
    );
    answers_from_its_header(
        dir.path(),
        "picture.jpg",
        &encode(3000, 2000, image::ImageFormat::Jpeg),
    );
}
