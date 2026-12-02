//! Loading the input history at startup must cost about the entries it keeps
//! (`docs/performance/memory.md`, `docs/input/history-persistence.md`).
//!
//! The store used to read `history.jsonl` whole into one buffer, decode it,
//! parse every entry — up to the 12,500 the file reaches before it is
//! compacted — drain all but the newest 10,000, and seed the recall buffer
//! with a copy of each, freeing the original behind it. A long-time user's
//! file sits between those counts, so every launch did that before the first
//! frame: on the file below (12,500 entries, 1.6 MB, keeping 733 KB of text)
//! the peak rose **3.28 MB** above where the load started, 4.48x the text it
//! keeps, with 1.50 MB left resident — and freeing the file-sized buffer on
//! the way raised the process's mmap threshold to its size, so later blocks
//! under 1.6 MB are carved from the heap and stay. The line reader
//! (`history::read_history_tail`) holds one line of the file and the newest
//! 10,000 entries, which `InputHistory::seed` keeps rather than copies:
//! **1.25 MB** at the peak and at rest (1.71x), and nothing file-sized is
//! ever freed. The gate allows 2.5x — the entries' own allocations are most
//! of what is above the text.
//!
//! An integration test of its own because the reading is process-wide: a
//! lone `#[test]` has nothing running beside it to pollute it.

use std::io::{BufWriter, Write};

use alter_zero::app::InputHistory;
use alter_zero::history;

/// A `/proc/self/status` field in KiB — `None` where `/proc` isn't available
/// (the gate then skips rather than asserting on noise).
fn status_kib(field: &str) -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let value = status.lines().find_map(|line| line.strip_prefix(field))?;
    value
        .trim_start_matches(':')
        .trim()
        .trim_end_matches(" kB")
        .trim()
        .parse()
        .ok()
}

/// Reset the peak (`VmHWM`) to what is resident now — Linux 4.0's
/// `clear_refs` value 5. `false` where the kernel refuses it.
fn reset_peak() -> bool {
    std::fs::write("/proc/self/clear_refs", "5").is_ok()
}

/// The entries the store keeps, and the count past which it compacts the
/// file (`tui::history_store`): a long-time user's file sits between them.
const KEEP: usize = 10_000;
const COMPACT_AT: usize = KEEP + KEEP / 4;

/// Write a history file of `entries` lines the way the store appends them —
/// each a prompt of the length people type — a line at a time. Returns the
/// bytes of text the newest [`KEEP`] hold.
fn write_history(path: &std::path::Path, entries: usize) -> usize {
    let mut out = BufWriter::new(std::fs::File::create(path).expect("create"));
    let mut kept = 0;
    for n in 0..entries {
        let text =
            format!("fix the failing test in module {n} and run cargo test again, then commit");
        if n + KEEP >= entries {
            kept += text.len();
        }
        history::write_history_line(&mut out, "5f1e3c-1a2b", 1_764_000_000 + n as u64, &text)
            .expect("write");
    }
    out.flush().expect("flush");
    kept
}

/// The startup load: the store's read, then the seed.
fn load(path: &std::path::Path) -> (InputHistory, usize) {
    let file = std::fs::File::open(path).expect("open");
    let tail = history::read_history_tail(std::io::BufReader::new(file), KEEP).expect("reads");
    let mut recall = InputHistory::default();
    recall.seed(tail.texts);
    (recall, tail.total)
}

#[test]
fn loading_the_input_history_costs_about_the_entries_it_keeps() {
    if status_kib("VmRSS").is_none() {
        eprintln!("no /proc — skipping the resident-memory gate");
        return;
    }
    let dir = tempfile::tempdir().expect("a temp dir");
    // Warm the load on a small file first (smaller than the allocator's mmap
    // threshold, so warming it moves nothing the reading below depends on).
    let small = dir.path().join("small.jsonl");
    write_history(&small, 100);
    drop(load(&small));
    let path = dir.path().join("history.jsonl");
    let kept = write_history(&path, COMPACT_AT);
    let file_bytes = std::fs::metadata(&path).expect("stat").len();

    let before = status_kib("VmRSS").expect("rss");
    if !reset_peak() {
        eprintln!("the kernel won't reset VmHWM — skipping the resident-memory gate");
        return;
    }
    let (recall, total) = load(&path);
    let peak = status_kib("VmHWM").expect("hwm").saturating_sub(before) * 1024;
    let retained = status_kib("VmRSS").expect("rss").saturating_sub(before) * 1024;
    assert_eq!(total, COMPACT_AT, "every entry is counted");
    assert_eq!(recall.search("module 12499").len(), 1, "the newest loads");
    assert!(recall.search("module 2499 ").is_empty(), "the oldest went");
    eprintln!(
        "a {file_bytes}-byte history of {COMPACT_AT} entries, keeping {KEEP} ({kept} bytes of \
         text): peak growth {peak} bytes ({:.2}x the kept text), {retained} bytes retained ({:.2}x)",
        peak as f64 / kept as f64,
        retained as f64 / kept as f64,
    );
    assert!(
        peak <= kept * 5 / 2,
        "loading a {file_bytes}-byte history raised the peak by {peak} bytes for {kept} bytes \
         of kept text — the file is being held whole, or every entry parsed and copied"
    );
}
