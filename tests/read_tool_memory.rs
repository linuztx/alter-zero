//! The `read` tool must cost memory in proportion to what it **returns** — at
//! most 2,000 numbered lines, cut to 64 KiB — not to the file it reads
//! (`docs/tools/tools.md`, `docs/performance/memory.md`).
//!
//! It read the whole file into memory first, decoded it whole again when it
//! was not valid UTF-8, and numbered the whole window before cutting it to the
//! cap: a 500 MB log cost the turn's thread half a gigabyte to a gigabyte for
//! an answer of 64 KiB. It streams the file now, keeps only as much of the
//! window as the answer can hold, and stops reading once the window is read.
//!
//! An integration test for the reason `model_parse_memory.rs` is one: the
//! reading is process-wide, and a lone `#[test]` in its own binary has
//! nothing running beside it to pollute it. It skips where `/proc` (or the
//! peak reset, Linux 4.0+) is absent.

use std::io::Write;
use std::path::Path;

use alter_zero::llm::exec::{RealToolExecutor, ToolExecutor};
use alter_zero::llm::tools::{ToolCallRequest, ToolOutcome};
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

/// The model's `read` of `path` from line `offset`.
fn read(path: &Path, offset: Option<usize>) -> ToolOutcome {
    let mut args = serde_json::json!({ "file_path": path });
    if let Some(offset) = offset {
        args["offset"] = offset.into();
    }
    let call = ToolCallRequest {
        id: "gate".to_string(),
        name: "read".to_string(),
        arguments: args.to_string(),
    };
    RealToolExecutor::new().execute(&call, &CancelToken::new(), &mut |_| {})
}

/// How far `read` raises the peak resident set, in KiB, and what it answered.
fn peak_of(path: &Path, offset: Option<usize>) -> (usize, ToolOutcome) {
    let before = status_kib("VmRSS").expect("rss");
    assert!(reset_peak());
    let out = read(path, offset);
    let peak = status_kib("VmHWM").expect("hwm").saturating_sub(before);
    (peak, out)
}

#[test]
fn reading_a_big_file_costs_what_the_answer_holds() {
    if status_kib("VmRSS").is_none() || !reset_peak() {
        eprintln!("no /proc peak reset — skipping the resident-memory probe");
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");

    // Warm the path, so the readings below are the file's cost and not
    // first-touch page faults.
    let warm = dir.path().join("warm.log");
    std::fs::write(&warm, "a\nb\n").expect("write");
    assert!(read(&warm, None).ok);

    // A 256 MB log, written a megabyte at a time — and one byte that is not
    // UTF-8, which made the whole-file read decode it whole a second time.
    let path = dir.path().join("big.log");
    let line = "2026-11-30T06:15:59Z INFO worker 17: processed request 0123456789abcdef in 12 ms\n";
    let per_block = (1 << 20) / line.len();
    let blocks = 256;
    {
        let mut file = std::io::BufWriter::new(std::fs::File::create(&path).expect("create"));
        let block = line.repeat(per_block);
        file.write_all(b"\xff not text\n").expect("write");
        for _ in 0..blocks {
            file.write_all(block.as_bytes()).expect("write");
        }
        file.flush().expect("flush");
    }
    let lines = 1 + per_block * blocks;
    let size = std::fs::metadata(&path).expect("stat").len();

    // The default window: the first 2,000 lines, cut to the cap.
    let (peak, out) = peak_of(&path, None);
    eprintln!("reading the head of a {size}-byte file raised the peak by {peak} KiB");
    assert!(out.ok, "{}", out.output);
    assert!(
        out.output
            .starts_with("   1 \u{FFFD} not text\n   2 2026-11-30")
    );
    assert!(out.truncated, "2,000 lines are more than the cap");
    assert!(
        peak < 16 * 1024,
        "reading the head of a {size}-byte file raised the peak resident set by {peak} KiB"
    );

    // A window at the end: the whole file read to get there.
    let (peak, out) = peak_of(&path, Some(lines - 1));
    eprintln!("reading the end of a {size}-byte file raised the peak by {peak} KiB");
    assert!(out.ok, "{}", out.output);
    assert_eq!(
        out.output,
        format!(
            "{} {}\n{lines} {}",
            lines - 1,
            line.trim_end(),
            line.trim_end()
        )
    );
    assert!(
        peak < 16 * 1024,
        "reading the end of a {size}-byte file raised the peak resident set by {peak} KiB"
    );
}
