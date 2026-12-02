//! A long command output's tail must cost memory in proportion to the text it
//! keeps — 48 KiB — not to how many lines that text is cut into
//! (`docs/tools/bash-tools.md`, `docs/performance/memory.md`).
//!
//! `pty::fold::HeadTail` keeps both ends of a command's output for the model,
//! and it kept the tail as a `String` a line: `yes` fills 48 KiB with 24,576
//! two-byte lines, which as strings of their own — a heap block each, and a
//! slot in the queue beside it — cost the process some 1.5 MiB for 48 KiB of
//! text, on every `bash` call that printed short lines past the cap. The tail
//! is one run of bytes now.
//!
//! An integration test for the reason `model_parse_memory.rs` is one: the
//! reading is process-wide, and a lone `#[test]` in its own binary has
//! nothing running beside it to pollute it. It skips where `/proc` is absent.

use alter_zero::pty::fold::{HeadTail, TAIL_BYTES};

/// The process's resident set in KiB.
fn rss_kib() -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let value = status.lines().find_map(|l| l.strip_prefix("VmRSS:"))?;
    value.trim().trim_end_matches(" kB").trim().parse().ok()
}

#[test]
fn a_tail_of_tiny_lines_costs_what_its_text_weighs() {
    if rss_kib().is_none() {
        eprintln!("no /proc — skipping the resident-memory probe");
        return;
    }
    // Warm the allocator with a tail of the same shape, then let it go, so
    // the reading below is the kept tail and not first-touch page faults.
    let mut warm = HeadTail::new();
    for _ in 0..1_000 {
        warm.push("y\n");
    }
    drop(warm);

    let before = rss_kib().expect("rss");
    let mut kept = HeadTail::new();
    // A `yes` printed well past the cap, a fold's worth of lines at a time.
    let batch = "y\n".repeat(512);
    for _ in 0..400 {
        kept.push(&batch);
    }
    let growth = rss_kib().expect("rss").saturating_sub(before);
    let rendered = kept.render(None);
    assert!(rendered.ends_with("y\ny\n"), "the tail is kept");
    eprintln!("a full tail of two-byte lines grew the resident set by {growth} KiB");
    assert!(
        growth < 4 * TAIL_BYTES / 1024,
        "a tail holding {TAIL_BYTES} bytes of two-byte lines grew the resident set by \
         {growth} KiB — each line is being kept as an allocation of its own"
    );
}
